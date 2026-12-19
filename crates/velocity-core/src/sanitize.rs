//! Filename safety. Filenames come from untrusted sources (URL paths,
//! Content-Disposition, extractor metadata) and must never escape the target
//! directory or produce names Windows refuses.

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Maximum length in bytes (well under the 255 limit of NTFS/ext4, leaving
/// room for `.velocity.part` and ` (n)` suffixes).
pub const MAX_NAME_BYTES: usize = 200;

/// Produce a single safe path component. Never returns an empty string.
pub fn sanitize_filename(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        let bad = c.is_control()
            || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || c == '\u{202E}' // right-to-left override (extension spoofing)
            || c == '\u{202D}';
        out.push(if bad { '_' } else { c });
    }
    // collapse whitespace, strip trailing dots/spaces (Windows) and leading dots
    let mut s: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    while s.ends_with('.') || s.ends_with(' ') {
        s.pop();
    }
    let s = s.trim_start_matches(['.', ' ']).to_string();
    let mut s = if s.is_empty() {
        "download".to_string()
    } else {
        s
    };

    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        s.insert(0, '_');
    }
    truncate_preserving_extension(&s, MAX_NAME_BYTES)
}

fn truncate_preserving_extension(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let (stem, ext) = match s.rfind('.') {
        Some(i) if s.len() - i <= 16 && i > 0 => (&s[..i], &s[i..]),
        _ => (s, ""),
    };
    let mut budget = max - ext.len();
    while !stem.is_char_boundary(budget) {
        budget -= 1;
    }
    format!("{}{}", &stem[..budget], ext)
}

/// Derive a filename from a URL path's last segment (percent-decoded).
pub fn filename_from_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let after_scheme = path.split_once("://").map_or(path, |(_, r)| r);
    let (_, p) = after_scheme.split_once('/')?;
    let last = p.rsplit('/').find(|s| !s.is_empty())?;
    let decoded = percent_decode(last);
    let name = sanitize_filename(&decoded);
    (name != "download").then_some(name)
}

/// Parse `Content-Disposition` for a filename (RFC 6266, incl. `filename*`).
pub fn filename_from_content_disposition(header: &str) -> Option<String> {
    let mut plain = None;
    for part in header.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("filename*=").map(|_| &part[10..]) {
            // charset'lang'value
            let v = v.trim().trim_matches('"');
            let value = v.splitn(3, '\'').nth(2).unwrap_or(v);
            return Some(sanitize_filename(&percent_decode(value)));
        }
        if lower.starts_with("filename=") {
            plain = Some(sanitize_filename(part[9..].trim().trim_matches('"')));
        }
    }
    plain
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn traversal_and_reserved() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize_filename("..\\..\\win.ini"), "_.._win.ini");
        assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_filename("nul"), "_nul");
        assert_eq!(sanitize_filename("   "), "download");
        assert_eq!(sanitize_filename("..."), "download");
        assert_eq!(sanitize_filename("a\u{202E}gpj.exe"), "a_gpj.exe");
        assert_eq!(sanitize_filename("name. . "), "name");
    }

    #[test]
    fn long_names_keep_extension() {
        let n = format!("{}.mp4", "a".repeat(400));
        let s = sanitize_filename(&n);
        assert!(s.len() <= MAX_NAME_BYTES && s.ends_with(".mp4"));
        let u = "é".repeat(300);
        assert!(sanitize_filename(&u).len() <= MAX_NAME_BYTES);
    }

    #[test]
    fn url_and_disposition() {
        assert_eq!(
            filename_from_url("https://x.com/a/b/My%20File.zip?x=1").as_deref(),
            Some("My File.zip")
        );
        assert_eq!(filename_from_url("https://x.com/"), None);
        assert_eq!(
            filename_from_url("https://x.com/a/%2e%2e%2f%2e%2e%2fevil"),
            Some("_.._evil".into())
        );
        assert_eq!(
            filename_from_content_disposition("attachment; filename=\"report.pdf\"").as_deref(),
            Some("report.pdf")
        );
        assert_eq!(
            filename_from_content_disposition(
                "attachment; filename=x; filename*=UTF-8''na%C3%AFve%20file.txt"
            )
            .as_deref(),
            Some("naïve file.txt")
        );
    }

    proptest! {
        #[test]
        fn sanitized_is_always_a_single_safe_component(s in ".*") {
            let out = sanitize_filename(&s);
            prop_assert!(!out.is_empty());
            prop_assert!(out.len() <= MAX_NAME_BYTES);
            prop_assert!(!out.contains(['/', '\\', ':', '\0']));
            prop_assert!(out != "." && out != "..");
            prop_assert!(!out.starts_with('.'));
            prop_assert!(!out.ends_with('.') && !out.ends_with(' '));
        }
    }
}
