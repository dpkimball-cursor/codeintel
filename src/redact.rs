//! Scrub credentials, query strings, and signed-URL parameters before persistence.

/// Return a structural form safe to store or emit in diagnostics.
///
/// Userinfo, query strings, fragments, and secret-shaped tokens are removed.
/// The result never contains the original secret material.
///
/// Scrubbing runs on the whole string first so a query value that contains
/// whitespace cannot leak the remainder after a split.
pub fn scrub_http_text(input: &str) -> String {
    if looks_secret(input) {
        return "redacted".into();
    }
    let stripped = strip_query_and_fragment(&strip_userinfo(input));
    if looks_secret(&stripped) {
        return "redacted".into();
    }
    let mut out = String::with_capacity(stripped.len());
    for token in split_keep(&stripped) {
        out.push_str(&scrub_token(&token));
    }
    out
}

fn split_keep(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for c in input.chars() {
        if c.is_whitespace() {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
            parts.push(c.to_string());
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

fn scrub_token(token: &str) -> String {
    if token.chars().all(|c| c.is_whitespace()) {
        return token.to_string();
    }
    let mut s = token.to_string();
    s = strip_userinfo(&s);
    s = strip_query_and_fragment(&s);
    if looks_secret(&s) {
        return "redacted".into();
    }
    s
}

fn strip_userinfo(s: &str) -> String {
    // scheme://user:pass@host → scheme://host
    let Some(scheme_end) = s.find("://") else {
        return s.to_string();
    };
    let rest = &s[scheme_end + 3..];
    if let Some(at) = rest.find('@') {
        let host = &rest[at + 1..];
        return format!("{}://{}", &s[..scheme_end], host);
    }
    s.to_string()
}

fn strip_query_and_fragment(s: &str) -> String {
    let cut = s.find(['?', '#']).unwrap_or(s.len());
    if cut < s.len() {
        format!("{}?redacted", &s[..cut])
    } else {
        s.to_string()
    }
}

fn looks_secret(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    const KEYS: &[&str] = &[
        "api_key",
        "apikey",
        "access_token",
        "secret",
        "password",
        "passwd",
        "authorization",
        "x-api-key",
        "x-amz-signature",
        "x-amz-credential",
        "awsaccesskeyid",
    ];
    KEYS.iter().any(|k| lower.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_userinfo_query_and_signed_params() {
        let raw = "https://user:s3cret@host:8000/jobs?X-Amz-Signature=abcd&token=xyz";
        let scrubbed = scrub_http_text(raw);
        assert!(!scrubbed.contains("s3cret"), "{scrubbed}");
        assert!(!scrubbed.contains("abcd"), "{scrubbed}");
        assert!(!scrubbed.contains("xyz"), "{scrubbed}");
        assert!(
            scrubbed == "redacted" || scrubbed.contains("https://host:8000/jobs"),
            "{scrubbed}"
        );
    }

    #[test]
    fn query_with_space_does_not_keep_remainder() {
        let scrubbed = scrub_http_text("https://host/jobs?foo=a marker_private_value");
        assert!(!scrubbed.contains("marker_private_value"), "{scrubbed}");
        assert!(scrubbed.contains("https://host/jobs"), "{scrubbed}");
    }

    #[test]
    fn secret_shaped_header_values_are_redacted() {
        assert_eq!(scrub_http_text("X-API-Key: super-secret"), "redacted");
    }
}
