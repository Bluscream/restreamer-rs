//! The crate's error type.

/// Everything that can go wrong talking to a Core server.
///
/// Messages never contain credentials or tokens.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server URL could not be parsed.
    #[error("invalid server URL: {0}")]
    InvalidUrl(#[from] url::ParseError),
    /// The server URL is not `http://` or `https://`.
    #[error("the server URL must start with http:// or https://, not {0}://")]
    UnsupportedScheme(String),
    /// The server URL has no host name.
    #[error("the server URL has no host")]
    MissingHost,
    /// The server could not be reached, or the connection broke.
    #[error("could not reach the server: {0}")]
    Transport(#[from] ureq::Error),
    /// The username or password was rejected.
    #[error("the server rejected the username or password")]
    Unauthorized,
    /// The server answered with an error status.
    #[error("the server answered {status}: {message}")]
    Api {
        /// HTTP status code.
        status: u16,
        /// The server's error message, or the status text.
        message: String,
    },
    /// The response body was not the JSON the API documents.
    #[error("unexpected response from the server: {0}")]
    Decode(#[from] serde_json::Error),
    /// Neither plain nor TLS RTMP ingest is enabled in the server config.
    #[error("RTMP ingest is disabled on the server")]
    RtmpDisabled,
    /// The server config holds an RTMP listen address without a port.
    #[error("the server's RTMP address {0:?} has no port")]
    InvalidRtmpAddress(String),
}

/// `Result` with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
