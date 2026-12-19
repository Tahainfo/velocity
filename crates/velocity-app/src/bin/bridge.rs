//! `velocity-bridge` — development transport for the UI.
//!
//! Exposes the same command/event contract as the Tauri shell over HTTP so
//! the React app can be developed and end-to-end tested in a normal browser
//! against the real engine. Binds to 127.0.0.1 only, requires a random token
//! on every request and only allows the Vite dev origin. Not shipped in
//! release builds of the desktop app.

use bytes::Bytes;
use futures_util::stream;
use http_body_util::{combinators::BoxBody, BodyExt, Full, StreamBody};
use hyper::{body::Frame, header, service::service_fn, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use rand::Rng;
use serde_json::Value;
use std::{convert::Infallible, path::PathBuf, sync::Arc};
use tokio::{net::TcpListener, sync::broadcast};
use velocity_app::{AppCore, EventSink};

type Body = BoxBody<Bytes, Infallible>;

struct BroadcastSink(broadcast::Sender<(String, Value)>);
impl EventSink for BroadcastSink {
    fn emit(&self, event: &str, payload: Value) {
        let _ = self.0.send((event.to_string(), payload));
    }
}

const ALLOWED_ORIGINS: &[&str] = &[
    "http://localhost:1420",
    "http://127.0.0.1:1420",
    "http://localhost:4173",
    "http://127.0.0.1:4173",
];

fn with_cors(mut r: Response<Body>, origin: Option<&str>) -> Response<Body> {
    if let Some(o) = origin.filter(|o| ALLOWED_ORIGINS.contains(o)) {
        let h = r.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, o.parse().unwrap());
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            "content-type, x-velocity-token".parse().unwrap(),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            "POST, GET, OPTIONS".parse().unwrap(),
        );
    }
    r
}

fn json(status: StatusCode, v: &Value) -> Response<Body> {
    let mut r = Response::new(Full::new(Bytes::from(v.to_string())).boxed());
    *r.status_mut() = status;
    r.headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    r
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();
    let mut args = std::env::args().skip(1);
    let mut data_dir = std::env::temp_dir().join("velocity-bridge");
    let mut port: u16 = 17890;
    let mut token: String = (0..32)
        .map(|_| format!("{:x}", rand::thread_rng().gen_range(0..16)))
        .collect();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data-dir" => data_dir = PathBuf::from(args.next().expect("--data-dir value")),
            "--port" => port = args.next().expect("--port value").parse()?,
            "--token" => token = args.next().expect("--token value"),
            _ => {}
        }
    }
    let (tx, _) = broadcast::channel(1024);
    let core = AppCore::new(
        data_dir.clone(),
        None,
        None,
        Arc::new(BroadcastSink(tx.clone())),
    )?;
    core.start_background();
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    println!(
        "velocity-bridge on http://127.0.0.1:{port} data={} token={token}",
        data_dir.display()
    );
    let token = Arc::new(token);
    loop {
        let (sock, _) = listener.accept().await?;
        let core = core.clone();
        let tx = tx.clone();
        let token = token.clone();
        tokio::spawn(async move {
            let svc = service_fn(move |req: Request<hyper::body::Incoming>| {
                let core = core.clone();
                let tx = tx.clone();
                let token = token.clone();
                async move {
                    let origin = req
                        .headers()
                        .get(header::ORIGIN)
                        .and_then(|o| o.to_str().ok())
                        .map(str::to_string);
                    if req.method() == Method::OPTIONS {
                        return Ok::<_, Infallible>(with_cors(
                            json(StatusCode::NO_CONTENT, &Value::Null),
                            origin.as_deref(),
                        ));
                    }
                    let q_token = req.uri().query().and_then(|q| {
                        q.split('&')
                            .find_map(|kv| kv.strip_prefix("token="))
                            .map(str::to_string)
                    });
                    let h_token = req
                        .headers()
                        .get("x-velocity-token")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    if h_token.or(q_token).as_deref() != Some(token.as_str()) {
                        return Ok(with_cors(
                            json(
                                StatusCode::UNAUTHORIZED,
                                &serde_json::json!({"code":"unauthorized","message":"bad token"}),
                            ),
                            origin.as_deref(),
                        ));
                    }
                    let path = req.uri().path().to_string();
                    let resp = if let Some(cmd) = path.strip_prefix("/invoke/") {
                        let cmd = cmd.to_string();
                        let body = req
                            .into_body()
                            .collect()
                            .await
                            .map(|b| b.to_bytes())
                            .unwrap_or_default();
                        let args: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                        match core.dispatch(&cmd, args).await {
                            Ok(v) => json(StatusCode::OK, &v),
                            Err(e) => {
                                json(StatusCode::BAD_REQUEST, &serde_json::to_value(&e).unwrap())
                            }
                        }
                    } else if path == "/events" {
                        let rx = tx.subscribe();
                        let s = stream::unfold(rx, |mut rx| async move {
                            loop {
                                match rx.recv().await {
                                    Ok((ev, payload)) => {
                                        let chunk = format!("event: {ev}\ndata: {payload}\n\n");
                                        return Some((
                                            Ok::<_, Infallible>(Frame::data(Bytes::from(chunk))),
                                            rx,
                                        ));
                                    }
                                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                                    Err(_) => return None,
                                }
                            }
                        });
                        let mut r = Response::new(BodyExt::boxed(StreamBody::new(s)));
                        r.headers_mut()
                            .insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
                        r.headers_mut()
                            .insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
                        r
                    } else {
                        json(
                            StatusCode::NOT_FOUND,
                            &serde_json::json!({"code":"not_found","message":"not found"}),
                        )
                    };
                    Ok(with_cors(resp, origin.as_deref()))
                }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(sock), svc)
                .await;
        });
    }
}
