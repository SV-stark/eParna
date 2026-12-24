use std::sync::LazyLock;
use std::time::Duration;

const USER_AGENT: &str = concat!(
    "eParna-Reader/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/SV-stark/eParna)"
);

/// Maximum response body size for lightweight JSON/XML API responses (8 MiB).
const MAX_API_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum response body size for downloaded books via OPDS (128 MiB).
const MAX_BOOK_BYTES: u64 = 128 * 1024 * 1024;

static HTTP_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent(USER_AGENT)
        .build();
    config.into()
});

static DOWNLOAD_AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(USER_AGENT)
        .build();
    config.into()
});

fn validate_http_url(url: &str) -> Result<&str, String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Ok(trimmed)
    } else {
        Err(format!(
            "Unsupported URL scheme (expected http:// or https://): {trimmed}"
        ))
    }
}

fn format_ureq_error(err: &ureq::Error) -> String {
    match err {
        ureq::Error::StatusCode(404) => "Not found (HTTP 404)".into(),
        ureq::Error::StatusCode(code) => format!("HTTP error {code}"),
        ureq::Error::Timeout(_) => "Request timed out".into(),
        other => other.to_string(),
    }
}

pub fn url_encode(s: &str) -> String {
    url_encode_inner(s, true)
}

pub fn url_encode_path(s: &str) -> String {
    url_encode_inner(s, false)
}

fn url_encode_inner(s: &str, space_as_plus: bool) -> String {
    let mut encoded = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            encoded.push(b as char);
        } else if b == b' ' {
            if space_as_plus {
                encoded.push('+');
            } else {
                encoded.push_str("%20");
            }
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    encoded
}

pub fn parse_dictionary_json(body: &str) -> String {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(body) else {
        return "No definition found".into();
    };
    let Some(entries) = json.as_array() else {
        return "No definition found".into();
    };
    let mut defs = Vec::new();
    for entry in entries {
        let Some(meanings) = entry.get("meanings").and_then(|m| m.as_array()) else {
            continue;
        };
        for meaning in meanings {
            let pos = meaning
                .get("partOfSpeech")
                .and_then(|p| p.as_str())
                .unwrap_or("");
            let Some(definitions) = meaning.get("definitions").and_then(|d| d.as_array()) else {
                continue;
            };
            for def in definitions {
                if let Some(text) = def.get("definition").and_then(|t| t.as_str()) {
                    if pos.is_empty() {
                        defs.push(text.to_string());
                    } else {
                        defs.push(format!("({pos}) {text}"));
                    }
                    if defs.len() >= 4 {
                        return defs.join("\n\n");
                    }
                }
            }
        }
    }
    if defs.is_empty() {
        "No definition found".into()
    } else {
        defs.join("\n\n")
    }
}

pub fn fetch_dictionary_definition(word: &str) -> String {
    let encoded = url_encode_path(word);
    let url = format!("https://api.dictionaryapi.dev/api/v2/entries/en/{encoded}");
    match HTTP_AGENT.get(&url).call() {
        Ok(resp) => match resp
            .into_body()
            .with_config()
            .limit(MAX_API_BYTES)
            .read_to_string()
        {
            Ok(body) => parse_dictionary_json(&body),
            Err(e) => format!("Failed to read dictionary response: {e}"),
        },
        Err(ureq::Error::StatusCode(404)) => format!("No definition found for \"{word}\""),
        Err(e) => format!("Lookup failed: {}", format_ureq_error(&e)),
    }
}

pub fn fetch_wikipedia_summary(word: &str) -> String {
    let query = url_encode_path(&word.replace(' ', "_"));
    let url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{query}");
    match HTTP_AGENT.get(&url).call() {
        Ok(resp) => {
            let body = match resp
                .into_body()
                .with_config()
                .limit(MAX_API_BYTES)
                .read_to_string()
            {
                Ok(b) => b,
                Err(e) => return format!("Failed to read Wikipedia response: {e}"),
            };
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body)
                && let Some(extract) = json.get("extract").and_then(|v| v.as_str())
            {
                extract.to_string()
            } else {
                "No summary found on Wikipedia".into()
            }
        }
        Err(ureq::Error::StatusCode(404)) => format!("No Wikipedia page found for \"{word}\""),
        Err(e) => format!("Wikipedia lookup failed: {}", format_ureq_error(&e)),
    }
}

pub fn fetch_translation(text: &str) -> String {
    let encoded = url_encode(text);
    let url = format!("https://api.mymemory.translated.net/get?q={encoded}&langpair=autodetect|en");
    match HTTP_AGENT.get(&url).call() {
        Ok(resp) => {
            let body = match resp
                .into_body()
                .with_config()
                .limit(MAX_API_BYTES)
                .read_to_string()
            {
                Ok(b) => b,
                Err(e) => return format!("Failed to read translation response: {e}"),
            };
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(trans) = json
                    .get("responseData")
                    .and_then(|d| d.get("translatedText"))
                    .and_then(|t| t.as_str())
                {
                    format!("Translation (en):\n{trans}")
                } else {
                    "Could not parse translation response".into()
                }
            } else {
                "Invalid translation response".into()
            }
        }
        Err(e) => format!("Translation failed: {}", format_ureq_error(&e)),
    }
}

pub fn fetch_opds_feed(url: &str) -> (String, Vec<(String, String)>) {
    let url = match validate_http_url(url) {
        Ok(u) => u,
        Err(e) => return (e, Vec::new()),
    };
    match HTTP_AGENT.get(url).call() {
        Ok(resp) => {
            let body = match resp
                .into_body()
                .with_config()
                .limit(MAX_API_BYTES)
                .read_to_string()
            {
                Ok(b) => b,
                Err(e) => return (format!("Read error: {e}"), Vec::new()),
            };
            let feed = if body.trim_start().starts_with('{') {
                ebook_rs::OpdsFeed::parse_json(&body)
            } else {
                ebook_rs::OpdsFeed::parse_atom_xml(&body)
            };
            match feed {
                Ok(f) => {
                    let entries: Vec<(String, String)> = f
                        .entries
                        .iter()
                        .map(|e| {
                            (
                                e.title.clone(),
                                e.download_link(None)
                                    .map(|l| l.href.clone())
                                    .unwrap_or_default(),
                            )
                        })
                        .collect();
                    let count = entries.len();
                    (format!("{count} entries"), entries)
                }
                Err(e) => (format!("Parse error: {e}"), Vec::new()),
            }
        }
        Err(e) => (
            format!("Fetch error: {}", format_ureq_error(&e)),
            Vec::new(),
        ),
    }
}

pub fn download_opds_book(href: &str) -> Result<Vec<u8>, String> {
    let url = validate_http_url(href)?;
    let resp = DOWNLOAD_AGENT
        .get(url)
        .call()
        .map_err(|e| format_ureq_error(&e))?;
    resp.into_body()
        .with_config()
        .limit(MAX_BOOK_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_encode() {
        assert_eq!(url_encode("hello world!"), "hello+world%21");
        assert_eq!(url_encode_path("hello world!"), "hello%20world%21");
        assert_eq!(url_encode("rust-lang_2024"), "rust-lang_2024");
    }

    #[test]
    fn test_validate_http_url() {
        assert!(validate_http_url("https://example.com/feed.xml").is_ok());
        assert!(validate_http_url(" http://localhost:8080/opds ").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("ftp://example.com/book.epub").is_err());
    }

    #[test]
    fn test_parse_dictionary_json_extracts_pos_and_escaped_quotes() {
        let sample = r#"[{
            "word": "leaf",
            "meanings": [{
                "partOfSpeech": "noun",
                "definitions": [{
                    "definition": "A \"flat\" green blade of a plant."
                }]
            }]
        }]"#;
        let parsed = parse_dictionary_json(sample);
        assert_eq!(parsed, "(noun) A \"flat\" green blade of a plant.");
    }

    #[test]
    fn test_parse_dictionary_json_handles_missing() {
        assert_eq!(parse_dictionary_json("{}"), "No definition found");
        assert_eq!(parse_dictionary_json("invalid"), "No definition found");
    }
}
