//! Signing in with GitHub, so Logbook knows who the user is there: their name,
//! and the emails their commits can have.
//!
//! GitHub shows a page where the user types a short code. What Logbook gets for
//! it can only read their profile and emails. It is used once and not kept, so
//! Logbook can't do anything on GitHub, also not later.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use ts_rs::TS;

use crate::db::Db;
use crate::error::{AppError, Result};
use crate::scanner::{self, Scanner};
use crate::{config, tracking};

/// Where it is kept in the `settings` table. Not a field of `Settings`, because
/// the window saves all of those at once and could bring an old account back.
const KEY: &str = "github";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GitHubAccount {
    pub login: String,
    /// Every email GitHub knows to be theirs, and the ones it hides them behind.
    pub emails: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct GitHubStatus {
    /// This build has an id to sign in with.
    pub available: bool,
    pub account: Option<GitHubAccount>,
    /// What the user has to type on GitHub, while Logbook waits for that.
    pub code: Option<String>,
    /// Why the last try failed.
    pub problem: Option<String>,
}

/// The sign-in that is going on.
#[derive(Default)]
pub struct SignIn(Mutex<Attempt>);

#[derive(Default)]
struct Attempt {
    /// Goes up with every start and cancel, so an older one knows it is over.
    number: u64,
    code: Option<String>,
    problem: Option<String>,
}

impl SignIn {
    fn lock(&self) -> MutexGuard<'_, Attempt> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, code: Option<String>) -> u64 {
        let mut attempt = self.lock();
        *attempt = Attempt {
            number: attempt.number + 1,
            code,
            problem: None,
        };
        attempt.number
    }

    fn is_current(&self, number: u64) -> bool {
        self.lock().number == number
    }

    pub fn cancel(&self) {
        self.begin(None);
    }
}

/// Where GitHub is. Tests use a stand-in.
#[derive(Debug, Clone)]
struct Site {
    client_id: String,
    web: String,
    api: String,
}

impl Site {
    fn current() -> Option<Self> {
        if cfg!(debug_assertions) {
            if let Ok(stand_in) = std::env::var(config::GITHUB_STAND_IN_ENV) {
                return Some(Self {
                    client_id: "stand-in".into(),
                    web: stand_in.clone(),
                    api: stand_in,
                });
            }
        }
        (!config::GITHUB_CLIENT_ID.is_empty()).then(|| Self {
            client_id: config::GITHUB_CLIENT_ID.into(),
            web: "https://github.com".into(),
            api: "https://api.github.com".into(),
        })
    }
}

/// `None` if nobody is signed in.
pub fn account(connection: &Connection) -> Result<Option<GitHubAccount>> {
    let stored: Option<String> = connection
        .query_row("SELECT value FROM settings WHERE key = ?1", [KEY], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(stored.and_then(|stored| serde_json::from_str(&stored).ok()))
}

pub fn status(db: &Db, sign_in: &SignIn) -> Result<GitHubStatus> {
    let account = db.with(|connection| account(connection))?;
    let attempt = sign_in.lock();
    Ok(GitHubStatus {
        available: Site::current().is_some(),
        account,
        code: attempt.code.clone(),
        problem: attempt.problem.clone(),
    })
}

/// Gets a code for the user to type on GitHub, and waits for that in the
/// background.
pub fn start(app: &AppHandle) -> Result<()> {
    let site = Site::current()
        .ok_or_else(|| AppError::InvalidInput("This build can't sign in to GitHub.".into()))?;
    let client = client()?;
    let asked = ask_for_code(&client, &site)?;
    let number = app.state::<SignIn>().begin(Some(asked.user_code.clone()));
    let app = app.clone();
    std::thread::Builder::new()
        .name("github".into())
        .spawn(move || {
            let sign_in = app.state::<SignIn>();
            let result = wait(&client, &site, &asked, || sign_in.is_current(number));
            // Cancelled, or the user started over.
            let Some(result) = result.transpose() else {
                return;
            };
            let result = result.and_then(|account| {
                if !sign_in.is_current(number) {
                    return Ok(());
                }
                store(&app, Some(&account))
            });
            let mut attempt = sign_in.lock();
            if attempt.number == number {
                attempt.code = None;
                attempt.problem = result.err().map(|error| error.to_string());
            }
            drop(attempt);
            scanner::announce(&app);
        })?;
    Ok(())
}

pub fn sign_out(app: &AppHandle) -> Result<()> {
    app.state::<SignIn>().cancel();
    store(app, None)?;
    scanner::announce(app);
    Ok(())
}

fn store(app: &AppHandle, account: Option<&GitHubAccount>) -> Result<()> {
    app.state::<Db>()
        .with(|connection| save(connection, account))?;
    app.state::<Scanner>().scan_all();
    Ok(())
}

/// Other emails can make other commits the user's, so every repo is read again.
fn save(connection: &mut Connection, account: Option<&GitHubAccount>) -> Result<()> {
    let transaction = connection.transaction()?;
    match account {
        Some(account) => transaction.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            (KEY, serde_json::to_string(account)?),
        )?,
        None => transaction.execute("DELETE FROM settings WHERE key = ?1", [KEY])?,
    };
    tracking::forget_tips(&transaction)?;
    transaction.commit()?;
    Ok(())
}

fn client() -> Result<Client> {
    Client::builder()
        // GitHub refuses programs that don't say what they are.
        .user_agent("Logbook")
        .timeout(config::GITHUB_TIMEOUT)
        .build()
        .map_err(unreachable)
}

fn unreachable(_: reqwest::Error) -> AppError {
    AppError::InvalidInput("GitHub can't be reached. Check your connection and try again.".into())
}

fn unexpected() -> AppError {
    AppError::InvalidInput("GitHub gave an answer Logbook doesn't understand. Try again.".into())
}

#[derive(Debug, Deserialize)]
struct Asked {
    device_code: String,
    user_code: String,
    expires_in: u64,
    /// How many seconds to wait between two questions.
    interval: u64,
}

fn ask_for_code(client: &Client, site: &Site) -> Result<Asked> {
    let url = format!("{}/login/device/code", site.web);
    let fields = [
        ("client_id", site.client_id.as_str()),
        ("scope", "read:user user:email"),
    ];
    let answer = json(form(client.post(url), &fields)?)?;
    serde_json::from_value(answer).map_err(|_| unexpected())
}

/// Returns `None` when `go_on` says it is over.
fn wait(
    client: &Client,
    site: &Site,
    asked: &Asked,
    go_on: impl Fn() -> bool,
) -> Result<Option<GitHubAccount>> {
    let url = format!("{}/login/oauth/access_token", site.web);
    let fields = [
        ("client_id", site.client_id.as_str()),
        ("device_code", asked.device_code.as_str()),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
    ];
    let deadline = Instant::now() + Duration::from_secs(asked.expires_in);
    let mut pause = asked.interval;
    let failed = |text: &str| Err(AppError::InvalidInput(text.into()));
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(pause));
        if !go_on() {
            return Ok(None);
        }
        // The connection can be gone for a moment.
        let Ok(answer) = form(client.post(&url), &fields).and_then(json) else {
            continue;
        };
        if let Some(token) = answer["access_token"].as_str() {
            return who(client, site, token).map(Some);
        }
        match answer["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => pause += 5,
            Some("access_denied") => return failed("You cancelled it on GitHub."),
            Some("expired_token") => break,
            _ => return Err(unexpected()),
        }
    }
    failed("The code is too old now. Sign in again to get a new one.")
}

fn who(client: &Client, site: &Site, token: &str) -> Result<GitHubAccount> {
    let get = |what: &str| {
        json(
            client
                .get(format!("{}/{what}", site.api))
                .bearer_auth(token),
        )
    };
    let user = get("user")?;
    let emails = get("user/emails")?;
    let (Some(login), Some(id)) = (user["login"].as_str(), user["id"].as_u64()) else {
        return Err(unexpected());
    };
    // It becomes part of a request to an AI.
    if !login
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(unexpected());
    }
    let verified = emails.as_array().into_iter().flatten();
    let verified = verified.filter(|email| email["verified"] == true);
    let mut all: Vec<String> = verified
        .filter_map(|email| email["email"].as_str())
        .map(str::to_lowercase)
        .collect();
    // For people who hide their email, and for commits made on the website.
    for hidden in [format!("{id}+{login}"), login.to_owned()] {
        let hidden = format!("{hidden}@users.noreply.github.com").to_lowercase();
        if !all.contains(&hidden) {
            all.push(hidden);
        }
    }
    Ok(GitHubAccount {
        login: login.to_owned(),
        emails: all,
    })
}

fn form(request: RequestBuilder, fields: &[(&str, &str)]) -> Result<RequestBuilder> {
    // Only to get the fields encoded.
    let url = reqwest::Url::parse_with_params("https://localhost", fields);
    let body = url.map_err(|_| unexpected())?;
    let kind = "application/x-www-form-urlencoded";
    Ok(request
        .header(header::CONTENT_TYPE, kind)
        .body(body.query().unwrap_or_default().to_owned()))
}

fn json(request: RequestBuilder) -> Result<Value> {
    let answer = request
        .header(header::ACCEPT, "application/json")
        .send()
        .map_err(unreachable)?;
    if !answer.status().is_success() {
        return Err(AppError::InvalidInput(format!(
            "GitHub refused it (error {}). Try again later.",
            answer.status().as_u16()
        )));
    }
    answer.json().map_err(|_| unexpected())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    /// Gives these answers in turn, and returns the requests.
    fn stand_in(answers: &'static [&'static str]) -> (Site, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for answer in answers {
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
                requests.push(request + &String::from_utf8(body).unwrap());
                let size = answer.len();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{answer}"
                )
                .unwrap();
            }
            requests
        });
        let site = Site {
            client_id: "an-id".into(),
            web: address.clone(),
            api: address,
        };
        (site, server)
    }

    const CODE: &str =
        r#"{"device_code": "long", "user_code": "AB-12", "expires_in": 60, "interval": 0}"#;

    #[test]
    fn signs_in_and_learns_the_emails() {
        let (site, server) = stand_in(&[
            CODE,
            r#"{"error": "authorization_pending"}"#,
            r#"{"access_token": "secret"}"#,
            r#"{"login": "Some-One", "id": 42}"#,
            r#"[{"email": "Me@example.com", "verified": true},
                {"email": "not-mine@example.com", "verified": false},
                {"email": "42+Some-One@users.noreply.github.com", "verified": true}]"#,
        ]);
        let client = client().unwrap();
        let asked = ask_for_code(&client, &site).unwrap();
        assert_eq!(asked.user_code, "AB-12");
        let account = wait(&client, &site, &asked, || true).unwrap().unwrap();
        assert_eq!(account.login, "Some-One");
        assert_eq!(
            account.emails,
            [
                "me@example.com",
                "42+some-one@users.noreply.github.com",
                "some-one@users.noreply.github.com"
            ]
        );
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /login/device/code"));
        assert!(requests[0].ends_with("client_id=an-id&scope=read%3Auser+user%3Aemail"));
        assert!(requests[1].contains("device_code=long"));
        assert!(requests[4].starts_with("GET /user/emails"));
        assert!(requests[4].contains("Bearer secret"));
    }

    #[test]
    fn says_why_it_failed_and_can_be_cancelled() {
        let (site, server) = stand_in(&[CODE, r#"{"error": "access_denied"}"#]);
        let client = client().unwrap();
        let asked = ask_for_code(&client, &site).unwrap();
        let error = wait(&client, &site, &asked, || true).unwrap_err();
        assert_eq!(error.to_string(), "You cancelled it on GitHub.");
        server.join().unwrap();

        assert!(wait(&client, &site, &asked, || false).unwrap().is_none());
        let late = Asked {
            expires_in: 0,
            ..asked
        };
        let error = wait(&client, &site, &late, || true).unwrap_err();
        assert!(error.to_string().contains("too old"));
    }

    #[test]
    fn the_account_survives_saving_the_settings() {
        use crate::settings::Settings;
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("logbook.db"));
        db.with(|c| {
            let me = GitHubAccount {
                login: "me".into(),
                emails: vec!["me@example.com".into()],
            };
            save(c, Some(&me))?;
            Settings::load(c)?.save(c)?;
            assert_eq!(account(c)?, Some(me));
            save(c, None)?;
            assert_eq!(account(c)?, None);
            Ok(())
        })
        .unwrap();
    }
}
