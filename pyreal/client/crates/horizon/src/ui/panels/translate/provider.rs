//! The translation services (RynthAi's `TranslateClient`), as the requests sent and the answers
//! read; the client itself sends them ([`super::engine::Call`]).
//!
//! ```text
//! google  Cloud Translation Basic v2   POST .../language/translate/v2  X-Goog-Api-Key: KEY  {q,target,format,source?}
//! deepl   DeepL API v2                 POST .../v2/translate  Authorization: DeepL-Auth-Key KEY
//!         (a key ending ":fx" is a Free plan key, for api-free.deepl.com)
//! libre   LibreTranslate               POST {server}/translate  {q,source,target,format,api_key?}
//! ```

use serde_json::{json, Value};

pub const GOOGLE_URL: &str = "https://translation.googleapis.com/language/translate/v2";
pub const DEEPL_PRO_URL: &str = "https://api.deepl.com/v2/translate";
pub const DEEPL_FREE_URL: &str = "https://api-free.deepl.com/v2/translate";
pub const LIBRE_URL: &str = "https://libretranslate.com";

/// A translation service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Google,
    DeepL,
    Libre,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Google, Self::DeepL, Self::Libre];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Google => "Google Cloud Translation",
            Self::DeepL => "DeepL",
            Self::Libre => "LibreTranslate",
        }
    }

    /// The address used when none is given.
    #[must_use]
    pub fn default_url(self, key: &str) -> &'static str {
        match self {
            Self::Google => GOOGLE_URL,
            Self::DeepL if free_key(key) => DEEPL_FREE_URL,
            Self::DeepL => DEEPL_PRO_URL,
            Self::Libre => LIBRE_URL,
        }
    }
}

fn free_key(key: &str) -> bool {
    key.trim().to_lowercase().ends_with(":fx")
}

/// What is said of an address [`address_ok`] refuses.
pub const NOT_SECURE: &str =
    "The address must begin with https:// unless the service runs on this computer.";

/// A request to send: where, its headers and its body (JSON).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// What a translation came back as: the words, and the language the service said they were in
/// (empty when it didn't say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translated {
    pub text: String,
    pub detected: String,
}

/// Whether chat and the key may be sent to `url`: over `https://`, or to this computer over
/// `http://` too. An empty one is the service's own.
#[must_use]
pub fn address_ok(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return true;
    }
    let lower = url.to_ascii_lowercase();
    let (secure, rest) = match (
        lower.strip_prefix("https://"),
        lower.strip_prefix("http://"),
    ) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return false,
    };
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    secure
        || host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn deepl_target(code: &str) -> String {
    match code.to_lowercase().as_str() {
        "en" => "EN-US".into(),
        "pt" => "PT-BR".into(),
        "zh-cn" => "ZH-HANS".into(),
        "zh-tw" => "ZH-HANT".into(),
        "no" => "NB".into(),
        c => c.to_uppercase(),
    }
}

fn deepl_source(code: &str) -> String {
    let b = super::languages::base(code);
    if b == "no" {
        "NB".into()
    } else {
        b.to_uppercase()
    }
}

fn libre_code(code: &str) -> String {
    match code.to_lowercase().as_str() {
        "zh-cn" => "zh".into(),
        "zh-tw" => "zt".into(),
        "no" => "nb".into(),
        c => c.into(),
    }
}

/// The request translating `text` from `source` (`auto` to let the service tell) into `target`.
///
/// # Errors
/// The service needs a key and none was given, or the address is not one to send to
/// ([`address_ok`]).
pub fn request(
    provider: Provider,
    key: &str,
    url: &str,
    text: &str,
    source: &str,
    target: &str,
) -> Result<Request, String> {
    let (key, url) = (key.trim(), url.trim());
    if !address_ok(url) {
        return Err(NOT_SECURE.into());
    }
    let source = (!source.eq_ignore_ascii_case(super::languages::AUTO) && !source.is_empty())
        .then_some(source);
    let json_header = ("Content-Type".to_owned(), "application/json".to_owned());
    match provider {
        Provider::Google => {
            if key.is_empty() {
                return Err("Google Cloud Translation requires an API key.".into());
            }
            let base = if url.is_empty() { GOOGLE_URL } else { url };
            let base = base.split('?').next().unwrap_or(base);
            let mut body = json!({"q": text, "target": target, "format": "text"});
            if let Some(s) = source {
                body["source"] = json!(s);
            }
            Ok(Request {
                url: base.to_owned(),
                headers: vec![json_header, ("X-Goog-Api-Key".to_owned(), key.to_owned())],
                body: body.to_string(),
            })
        }
        Provider::DeepL => {
            if key.is_empty() {
                return Err("DeepL requires an API key. Free plan keys end in :fx.".into());
            }
            let endpoint = if url.is_empty() {
                provider.default_url(key)
            } else {
                url
            };
            let mut body = json!({"text": [text], "target_lang": deepl_target(target)});
            if let Some(s) = source {
                body["source_lang"] = json!(deepl_source(s));
            }
            Ok(Request {
                url: endpoint.to_owned(),
                headers: vec![
                    json_header,
                    ("Authorization".to_owned(), format!("DeepL-Auth-Key {key}")),
                ],
                body: body.to_string(),
            })
        }
        Provider::Libre => {
            let server = if url.is_empty() { LIBRE_URL } else { url }.trim_end_matches('/');
            let endpoint = if server.to_lowercase().ends_with("/translate") {
                server.to_owned()
            } else {
                format!("{server}/translate")
            };
            let mut body = json!({
                "q": text,
                "source": source.map_or_else(|| "auto".to_owned(), libre_code),
                "target": libre_code(target),
                "format": "text",
            });
            if !key.is_empty() {
                body["api_key"] = json!(key);
            }
            Ok(Request {
                url: endpoint,
                headers: vec![json_header],
                body: body.to_string(),
            })
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

/// The few entities Google leaves in its text.
fn html_decode(s: &str) -> String {
    s.replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// What the service answered with `status` and `body`.
///
/// # Errors
/// The service refused, or answered with something else.
pub fn answer(
    provider: Provider,
    status: u16,
    body: &str,
    source: &str,
) -> Result<Translated, String> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if status != 200 {
        let detail = match &v["error"] {
            Value::Object(e) => e
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            Value::String(s) => s.clone(),
            _ => v["message"].as_str().unwrap_or("").to_owned(),
        };
        let hint = match status {
            401 | 403 => " (check the API key)",
            429 => " (request limit reached)",
            456 => " (DeepL quota reached)",
            _ => "",
        };
        let detail = if detail.is_empty() && v.is_null() {
            truncate(body, 160)
        } else {
            detail
        };
        return Err(if detail.is_empty() {
            format!("HTTP {status}{hint}")
        } else {
            format!("HTTP {status}{hint}: {}", truncate(&detail, 200))
        });
    }
    let auto = source.eq_ignore_ascii_case(super::languages::AUTO);
    let given = if auto {
        String::new()
    } else {
        source.to_owned()
    };
    let got = match provider {
        Provider::Google => v["data"]["translations"].get(0).map(|t| Translated {
            text: html_decode(t["translatedText"].as_str().unwrap_or("")),
            detected: t["detectedSourceLanguage"]
                .as_str()
                .map_or_else(|| given.clone(), str::to_owned),
        }),
        Provider::DeepL => v["translations"].get(0).map(|t| Translated {
            text: t["text"].as_str().unwrap_or("").to_owned(),
            detected: t["detected_source_language"]
                .as_str()
                .unwrap_or("")
                .to_lowercase(),
        }),
        Provider::Libre => v["translatedText"].as_str().map(|t| Translated {
            text: t.to_owned(),
            detected: v["detectedLanguage"]["language"]
                .as_str()
                .map_or_else(|| given.clone(), str::to_owned),
        }),
    };
    got.ok_or_else(|| {
        format!(
            "{} returned an unexpected response: {}",
            provider.name(),
            truncate(body, 160)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_sent_over_plain_http_but_to_this_computer() {
        for ok in [
            "",
            "https://translate.example.org",
            "http://localhost:5000/",
            "HTTP://LOCALHOST:5000",
            "http://127.0.0.1:5000/translate",
            "http://[::1]:5000",
        ] {
            assert!(address_ok(ok), "{ok}");
        }
        for refused in [
            "http://translate.example.org",
            "http://192.168.1.5:5000",
            "http://localhost.example.org",
            "http://localhost@example.org",
            "http://example.org\\@localhost",
            "localhost:5000",
            "https://",
            "ftp://localhost",
        ] {
            assert!(!address_ok(refused), "{refused}");
            for p in Provider::ALL {
                assert_eq!(
                    request(p, "k", refused, "hola", "auto", "en").unwrap_err(),
                    NOT_SECURE
                );
            }
        }
    }

    #[test]
    fn each_service_is_asked_as_it_takes_it_and_its_answer_read() {
        let r = request(Provider::Google, "k+y", "", "hola", "auto", "en").unwrap();
        assert_eq!(r.url, GOOGLE_URL, "the key is in no address");
        assert!(r.headers.contains(&("X-Goog-Api-Key".into(), "k+y".into())));
        let body: Value = serde_json::from_str(&r.body).unwrap();
        assert!(body.get("source").is_none() && body["target"] == "en");
        let r = request(Provider::DeepL, "abc:fx", "", "hola", "es", "en").unwrap();
        assert_eq!(r.url, DEEPL_FREE_URL);
        assert!(r
            .headers
            .contains(&("Authorization".into(), "DeepL-Auth-Key abc:fx".into())));
        assert!(r.body.contains("\"EN-US\"") && r.body.contains("\"ES\""));
        let r = request(
            Provider::Libre,
            "",
            "http://localhost:5000/",
            "hola",
            "auto",
            "zh-TW",
        )
        .unwrap();
        assert_eq!(r.url, "http://localhost:5000/translate");
        assert!(r.body.contains("\"zt\"") && !r.body.contains("api_key"));
        assert!(request(Provider::Google, " ", "", "x", "auto", "en").is_err());

        let g = r#"{"data":{"translations":[{"translatedText":"it&#39;s ok","detectedSourceLanguage":"es"}]}}"#;
        assert_eq!(
            answer(Provider::Google, 200, g, "auto").unwrap(),
            Translated {
                text: "it's ok".into(),
                detected: "es".into()
            }
        );
        let d = r#"{"translations":[{"detected_source_language":"DE","text":"hi"}]}"#;
        assert_eq!(
            answer(Provider::DeepL, 200, d, "auto").unwrap().detected,
            "de"
        );
        let e = r#"{"error":{"code":403,"message":"API key not valid."}}"#;
        assert_eq!(
            answer(Provider::Google, 403, e, "auto").unwrap_err(),
            "HTTP 403 (check the API key): API key not valid."
        );
        assert!(answer(Provider::Libre, 200, "{}", "auto").is_err());
    }
}
