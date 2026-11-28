//! A blocking Core v3 API client with JWT login and refresh.

use std::fmt;
use std::time::Duration;

use serde::de::DeserializeOwned;
use url::Url;

use crate::error::{Error, Result};
use crate::model::ProcessId;
use crate::wire::{
    About, ApiError, Command, CommandBody, ConfigEnvelope, Login, Process, Refreshed, RtmpConfig,
    Tokens, redacted,
};

/// Username and password of a Core user (the Restreamer admin login).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Credentials {
    /// Username.
    pub username: String,
    /// Password; never logged or shown by `Debug`.
    pub password: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("password", &redacted(&self.password))
            .finish()
    }
}

/// A request body, rebuilt for the retry after a token refresh.
enum Body {
    None,
    Json(serde_json::Value),
}

/// Blocking client for one Core server.
///
/// Every call blocks for at most the timeout given to [`Client::new`]
/// (per HTTP request; a call that has to log in first makes up to three).
/// Run it on a worker thread, never on a UI thread.
///
/// The client logs in on first use, refreshes the access token when the
/// server answers 401, and logs in again if the refresh token has expired
/// too.
pub struct Client {
    base: Url,
    agent: ureq::Agent,
    credentials: Credentials,
    tokens: Option<Tokens>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base.as_str())
            .field("credentials", &self.credentials)
            .field("logged_in", &self.tokens.is_some())
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client for the server at `base` (e.g. `http://restreamer.example:8080`;
    /// a path prefix such as `https://example.com/restreamer/` is kept).
    /// Does not connect yet.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidUrl`], [`Error::UnsupportedScheme`] or
    /// [`Error::MissingHost`] if `base` is not an absolute HTTP(S) URL.
    pub fn new(base: &str, credentials: Credentials, timeout: Duration) -> Result<Self> {
        let base = Url::parse(base.trim())?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(Error::UnsupportedScheme(base.scheme().to_owned()));
        }
        if base.host_str().is_none_or(str::is_empty) {
            return Err(Error::MissingHost);
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Self {
            base,
            agent,
            credentials,
            tokens: None,
        })
    }

    /// The server URL this client talks to.
    #[must_use]
    pub fn base_url(&self) -> &Url {
        &self.base
    }

    /// Server identity and version (`GET /api`, no login needed).
    ///
    /// # Errors
    ///
    /// Transport, status and decoding errors.
    pub fn about(&mut self) -> Result<About> {
        let url = self.endpoint(&["api"]);
        let (status, body) = self.request(&url, &Body::None, None)?;
        decode(status, &body)
    }

    /// Logs in (`POST /api/login`), replacing any tokens held.
    ///
    /// # Errors
    ///
    /// [`Error::Unauthorized`] for a wrong username or password, otherwise
    /// transport, status and decoding errors.
    pub fn login(&mut self) -> Result<()> {
        self.tokens = None;
        let url = self.endpoint(&["api", "login"]);
        let login = serde_json::to_value(Login {
            username: &self.credentials.username,
            password: &self.credentials.password,
        })?;
        let (status, body) = self.request(&url, &Body::Json(login), None)?;
        if matches!(status, 401 | 403) {
            return Err(Error::Unauthorized);
        }
        self.tokens = Some(decode(status, &body)?);
        log::debug!("logged in to {}", self.base);
        Ok(())
    }

    /// All processes with their state and metadata
    /// (`GET /api/v3/process?filter=state,metadata`).
    ///
    /// # Errors
    ///
    /// Login, transport, status and decoding errors.
    pub fn processes(&mut self) -> Result<Vec<Process>> {
        let mut url = self.endpoint(&["api", "v3", "process"]);
        url.query_pairs_mut()
            .append_pair("filter", "state,metadata");
        let body = self.authed(&url, &Body::None)?;
        Ok(serde_json::from_str(&body)?)
    }

    /// Sends `command` to a process (`PUT /api/v3/process/{id}/command`).
    ///
    /// # Errors
    ///
    /// Login, transport and status errors; 404 if the process is gone.
    pub fn command(&mut self, id: &ProcessId, command: Command) -> Result<()> {
        let url = self.endpoint(&["api", "v3", "process", id.as_str(), "command"]);
        let body = serde_json::to_value(CommandBody { command })?;
        self.authed(&url, &Body::Json(body))?;
        log::info!("sent {command} to {id}");
        Ok(())
    }

    /// The server's RTMP settings, including its token (`GET /api/v3/config`).
    ///
    /// # Errors
    ///
    /// Login, transport, status and decoding errors.
    pub fn rtmp_config(&mut self) -> Result<RtmpConfig> {
        let url = self.endpoint(&["api", "v3", "config"]);
        let body = self.authed(&url, &Body::None)?;
        let envelope: ConfigEnvelope = serde_json::from_str(&body)?;
        Ok(envelope.config.rtmp)
    }

    /// `base` with `segments` appended, each percent-encoded as needed.
    fn endpoint(&self, segments: &[&str]) -> Url {
        let mut url = self.base.clone();
        url.set_query(None);
        url.set_fragment(None);
        // `new` rejected URLs that cannot be a base (no host), so this succeeds.
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url
    }

    /// A request with the access token; on 401 refreshes (or logs in
    /// again) and retries once. Returns the body of a 2xx response.
    fn authed(&mut self, url: &Url, body: &Body) -> Result<String> {
        if self.tokens.is_none() {
            self.login()?;
        }
        let (mut status, mut text) = self.request(url, body, self.access_token())?;
        if status == 401 {
            if let Err(err) = self.refresh() {
                log::debug!("token refresh failed ({err}); logging in again");
                self.login()?;
            }
            (status, text) = self.request(url, body, self.access_token())?;
        }
        check(status, &text)?;
        Ok(text)
    }

    /// Swaps the refresh token for a new access token (`GET /api/login/refresh`).
    fn refresh(&mut self) -> Result<()> {
        let url = self.endpoint(&["api", "login", "refresh"]);
        let refresh_token = self
            .tokens
            .as_ref()
            .map(|tokens| tokens.refresh_token.clone())
            .ok_or(Error::Unauthorized)?;
        let (status, body) = self.request(&url, &Body::None, Some(&refresh_token))?;
        let refreshed: Refreshed = decode(status, &body)?;
        if let Some(tokens) = &mut self.tokens {
            tokens.access_token = refreshed.access_token;
        }
        Ok(())
    }

    fn access_token(&self) -> Option<&str> {
        self.tokens
            .as_ref()
            .map(|tokens| tokens.access_token.as_str())
    }

    /// One HTTP exchange: GET without a body, POST to `/api/login`, PUT
    /// otherwise. Returns the status and body whatever the status.
    fn request(&self, url: &Url, body: &Body, bearer: Option<&str>) -> Result<(u16, String)> {
        let auth = bearer.map(|token| format!("Bearer {token}"));
        let mut response = match body {
            Body::None => {
                let mut request = self.agent.get(url.as_str());
                if let Some(auth) = &auth {
                    request = request.header("Authorization", auth);
                }
                request.call()?
            }
            Body::Json(json) => {
                let is_login = url.path().ends_with("/api/login");
                let mut request = if is_login {
                    self.agent.post(url.as_str())
                } else {
                    self.agent.put(url.as_str())
                };
                if let Some(auth) = &auth {
                    request = request.header("Authorization", auth);
                }
                request.send_json(json)?
            }
        };
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string()?;
        Ok((status, text))
    }
}

/// `Ok` for 2xx; otherwise the server's error message.
fn check(status: u16, body: &str) -> Result<()> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    if status == 401 {
        return Err(Error::Unauthorized);
    }
    let error: ApiError = serde_json::from_str(body).unwrap_or_default();
    let mut message = error.message;
    if !error.details.is_empty() {
        message = format!("{message} ({})", error.details.join("; "));
    }
    if message.is_empty() {
        message = format!("HTTP {status}");
    }
    Err(Error::Api { status, message })
}

fn decode<T: DeserializeOwned>(status: u16, body: &str) -> Result<T> {
    check(status, body)?;
    Ok(serde_json::from_str(body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(base: &str) -> Result<Client> {
        Client::new(base, Credentials::default(), Duration::from_secs(1))
    }

    #[test]
    fn rejects_non_http_urls() {
        assert!(matches!(client("rtmp://host"), Err(Error::UnsupportedScheme(s)) if s == "rtmp"));
        assert!(matches!(client("not a url"), Err(Error::InvalidUrl(_))));
        assert!(matches!(
            client("http://"),
            Err(Error::InvalidUrl(_) | Error::MissingHost)
        ));
    }

    #[test]
    fn endpoints_keep_a_path_prefix_and_encode_ids() {
        let client = client("https://example.com/restreamer/?x=1").unwrap();
        let id = "restreamer-ui:egress:rtmp:11111111-2222-4333-8444-555555555555";
        assert_eq!(
            client
                .endpoint(&["api", "v3", "process", id, "command"])
                .as_str(),
            format!("https://example.com/restreamer/api/v3/process/{id}/command")
        );
        let client = super::Client::new(
            "http://host:8080",
            Credentials::default(),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(client.endpoint(&["api"]).as_str(), "http://host:8080/api");
    }

    #[test]
    fn error_bodies_become_messages() {
        let err = check(
            404,
            r#"{"code":404,"message":"Unknown process ID","details":["x"]}"#,
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "the server answered 404: Unknown process ID (x)"
        );
        let err = check(502, "<html>bad gateway</html>").unwrap_err();
        assert_eq!(err.to_string(), "the server answered 502: HTTP 502");
        assert!(matches!(check(401, ""), Err(Error::Unauthorized)));
    }

    #[test]
    fn debug_hides_the_password() {
        let credentials = Credentials {
            username: "admin".into(),
            password: "hunter2".into(),
        };
        let client = Client::new("http://host", credentials, Duration::from_secs(1)).unwrap();
        let debug = format!("{client:?}");
        assert!(
            debug.contains("admin") && !debug.contains("hunter2"),
            "{debug}"
        );
    }
}
