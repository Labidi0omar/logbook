//! Any OpenAI-compatible endpoint, for people without a coding-agent CLI. It
//! can't open files, so it only sees what is in the prompt.

use std::path::Path;
use std::time::Duration;

use keyring::Entry;
use reqwest::blocking::Client;
use serde_json::{json, Value};

use super::{Failure, Provider, ProviderId};
use crate::cards::clip;
use crate::config;
use crate::error::Result as AppResult;

pub struct Api {
    base_url: String,
    model: String,
    key: Option<String>,
    timeout: Duration,
}

impl Api {
    /// `None` until a URL and a model are set.
    pub fn new(base_url: &str, model: &str, key: Option<String>) -> Option<Self> {
        (!base_url.is_empty() && !model.is_empty()).then(|| Self {
            base_url: base_url.to_owned(),
            model: model.to_owned(),
            key,
            timeout: config::AI_TIMEOUT,
        })
    }
}

impl Provider for Api {
    fn id(&self) -> ProviderId {
        ProviderId::Api
    }

    fn reads_repo(&self) -> bool {
        false
    }

    fn ask(&self, _folder: &Path, prompt: &str) -> Result<String, Failure> {
        // The address can hold a password, so it is left out of messages.
        let unreachable = |error: reqwest::Error| {
            let reason = if error.is_timeout() {
                format!("didn't answer within {} seconds", self.timeout.as_secs())
            } else if error.is_connect() {
                "can't be reached".to_owned()
            } else {
                format!("failed: {}", error.without_url())
            };
            Failure::new(format!("The custom endpoint {reason}."), "")
        };
        let client = Client::builder()
            .timeout(self.timeout)
            .build()
            .map_err(unreachable)?;
        let mut request = client
            .post(format!("{}/chat/completions", self.base_url))
            .json(&json!({
                "model": self.model,
                "messages": [{"role": "user", "content": prompt}],
                "stream": false,
            }));
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        let response = request.send().map_err(unreachable)?;
        let status = response.status();
        let body = response.text().map_err(unreachable)?;
        if !status.is_success() {
            let reason = match status.as_u16() {
                401 | 403 => "refused the key".to_owned(),
                404 => "doesn't know that address or model".to_owned(),
                429 => "says the limit is reached".to_owned(),
                code => format!("answered with error {code}"),
            };
            return Err(Failure::new(format!("The custom endpoint {reason}."), body));
        }
        let answer = serde_json::from_str::<Value>(&body).ok().and_then(|body| {
            let text = body["choices"][0]["message"]["content"].as_str();
            text.map(str::to_owned)
        });
        answer.ok_or_else(|| {
            Failure::new(
                "The custom endpoint's answer isn't in the OpenAI format.",
                clip(&body, config::AI_LOG_LENGTH),
            )
        })
    }
}

/// The key lives in the system's keychain and nowhere else.
fn entry() -> AppResult<Entry> {
    Ok(Entry::new("app.logbook.desktop", "custom-api-key")?)
}

pub fn key() -> AppResult<Option<String>> {
    match entry()?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// An empty key removes the stored one.
pub fn set_key(key: &str) -> AppResult<()> {
    let key = key.trim();
    if !key.is_empty() {
        return Ok(entry()?.set_password(key)?);
    }
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// Answers one request, and returns what was asked.
    fn serve(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            stream.write_all(answer.as_bytes()).unwrap();
            request + &String::from_utf8(body).unwrap()
        });
        (address, server)
    }

    fn ask(address: &str) -> Result<String, Failure> {
        Api::new(address, "a-model", Some("secret".into()))
            .unwrap()
            .ask(Path::new("."), "hello")
    }

    #[test]
    fn sends_the_prompt_and_reads_the_answer() {
        let body = r#"{"choices": [{"message": {"content": "hi"}}]}"#;
        let (address, server) = serve("200 OK", body);
        assert_eq!(ask(&address).unwrap(), "hi");
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions"));
        assert!(request
            .to_lowercase()
            .contains("authorization: bearer secret"));
        assert!(request.contains("\"a-model\"") && request.contains("\"hello\""));
    }

    #[test]
    fn failures_are_readable_and_never_show_the_address() {
        let (address, _server) = serve("401 Unauthorized", "no");
        let message = ask(&address).unwrap_err().message;
        assert_eq!(message, "The custom endpoint refused the key.");
        let (address, _server) = serve("200 OK", "<html>");
        let failure = ask(&address).unwrap_err();
        assert!(failure.message.contains("OpenAI format"));
        assert_eq!(failure.output, "<html>");

        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", free.local_addr().unwrap());
        drop(free);
        let message = ask(&address).unwrap_err().message;
        assert_eq!(message, "The custom endpoint can't be reached.");
    }

    #[test]
    fn needs_an_address_and_a_model() {
        assert!(Api::new("", "a-model", None).is_none());
        assert!(Api::new("http://localhost:11434/v1", "", None).is_none());
    }
}
