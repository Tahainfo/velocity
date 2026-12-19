use clap::Parser;

#[derive(Parser)]
#[command(about = "VELOCITY controlled benchmark/test HTTP server")]
struct Args {
    #[arg(long, default_value = "127.0.0.1:8090")]
    addr: std::net::SocketAddr,
    /// Serve files under this folder at /static/... (fixtures)
    #[arg(long)]
    static_root: Option<std::path::PathBuf>,
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let args = Args::parse();
    let s = velocity_bench_server::spawn_with_root(args.addr, args.static_root).await?;
    println!("velocity-bench-server listening on http://{}", s.addr);
    println!(
        "try: curl -o /dev/null {}",
        s.url("/file/104857600?rate=5000000")
    );
    tokio::signal::ctrl_c().await?;
    Ok(())
}
