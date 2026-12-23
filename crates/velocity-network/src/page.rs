use crate::policy::NetworkPolicy;
use reqwest::{header::CONTENT_TYPE, Client, Url};

const MAX_HTML: usize = 1024 * 1024;
/// Frames that are common on ordinary pages and never hold the page's video.
const NOT_PLAYERS: &[&str] = &[
    "googletagmanager.com",
    "www.google.com",
    "doubleclick.net",
    "recaptcha.net",
    "hcaptcha.com",
    "challenges.cloudflare.com",
    "facebook.com",
    "stripe.com",
];

fn same_site(host: &str, other: &str) -> bool {
    host == other || host.ends_with(&format!(".{other}")) || other.ends_with(&format!(".{host}"))
}

fn has_foreign_frame(html: &str, page: &Url) -> bool {
    let lower = html.to_ascii_lowercase(); // keeps byte offsets
    let host = page.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    lower.match_indices("<iframe").any(|(start, _)| {
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let Some(at) = lower[start..end].find("src=") else {
            return false;
        };
        let value = &html[start + at + 4..end];
        let src = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next(),
            _ => value.split_ascii_whitespace().next(),
        };
        src.and_then(|s| page.join(s.trim()).ok())
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .and_then(|u| u.host_str().map(str::to_string))
            .is_some_and(|h| !same_site(&h, host) && !NOT_PLAYERS.iter().any(|n| same_site(&h, n)))
    })
}

/// Whether the HTML page at `url` shows a frame from another website. Used
/// only to explain why no video was found; any failure means "no".
pub async fn shows_foreign_frame(client: &Client, policy: &NetworkPolicy, url: &str) -> bool {
    let Ok(parsed) = policy.parse_and_check(url) else {
        return false;
    };
    let Ok(mut resp) = client.get(parsed).send().await else {
        return false;
    };
    let is_html = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if !resp.status().is_success() || !is_html {
        return false;
    }
    let page = resp.url().clone();
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_HTML {
            break;
        }
    }
    has_foreign_frame(&String::from_utf8_lossy(&body), &page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_frames_from_other_sites() {
        let page = Url::parse("https://www.site.example/watch/1").unwrap();
        let yes = [
            r#"<iframe width=1 src="https://player.other.example/e/1"></iframe>"#,
            "<IFRAME data-src='//player.other.example/e/1'>",
            "é<iframe src=https://player.other.example/x allowfullscreen>",
        ];
        let no = [
            "",
            "<iframe",
            "<iframe src=\"/embed/1\">",
            "<iframe src=\"https://cdn.site.example/embed/1\">",
            "<iframe src=\"https://www.googletagmanager.com/ns.html\">",
            "<iframe src=\"about:blank\">",
            "<img src=\"https://player.other.example/x\">",
        ];
        for h in yes {
            assert!(has_foreign_frame(h, &page), "{h}");
        }
        for h in no {
            assert!(!has_foreign_frame(h, &page), "{h}");
        }
    }
}
