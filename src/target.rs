//! Where an encoder (OBS, ffmpeg, …) publishes into a channel over RTMP.

use std::fmt;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use url::Url;

use crate::error::{Error, Result};
use crate::model::ChannelId;
use crate::wire::{RtmpConfig, redacted};

/// Characters JavaScript's `encodeURIComponent` leaves alone; the Restreamer
/// UI encodes the token with it.
const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// An RTMP publish target split the way OBS's "Custom" service wants it.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PublishTarget {
    /// Server URL including the RTMP app, e.g. `rtmp://host:1935/`.
    pub server: String,
    /// Stream key: `<channel>.stream`, plus `?token=…` if the server has one.
    pub key: String,
}

impl fmt::Debug for PublishTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishTarget")
            .field("server", &self.server)
            .field("key", &redacted(&self.key))
            .finish()
    }
}

impl PublishTarget {
    /// The RTMP target for publishing into `channel`.
    ///
    /// The host comes from `server_url` (the address this client reaches
    /// the server on); port, app and token from the server's RTMP config.
    /// Plain RTMP is preferred when both listeners are enabled.
    ///
    /// # Errors
    ///
    /// [`Error::RtmpDisabled`] if neither listener is enabled,
    /// [`Error::MissingHost`] if `server_url` has no host, and
    /// [`Error::InvalidRtmpAddress`] if the listen address has no port.
    pub fn rtmp(server_url: &Url, rtmp: &RtmpConfig, channel: ChannelId) -> Result<Self> {
        let (scheme, address) = if rtmp.enable {
            ("rtmp", &rtmp.address)
        } else if rtmp.enable_tls {
            ("rtmps", &rtmp.address_tls)
        } else {
            return Err(Error::RtmpDisabled);
        };
        let host = server_url.host_str().ok_or(Error::MissingHost)?;
        let port = address
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse::<u16>().ok())
            .ok_or_else(|| Error::InvalidRtmpAddress(address.clone()))?;
        let app = rtmp.app.trim().trim_matches('/');
        let app = if app.is_empty() {
            "/".to_owned()
        } else {
            format!("/{app}/")
        };
        let mut key = format!("{channel}.stream");
        if !rtmp.token.is_empty() {
            key.push_str("?token=");
            key.extend(utf8_percent_encode(&rtmp.token, URI_COMPONENT));
        }
        Ok(Self {
            server: format!("{scheme}://{host}:{port}{app}"),
            key,
        })
    }
}

impl PublishTarget {
    /// Server and key joined into one URL. Core plays the stream from the
    /// same address, so this is also the channel's RTMP playback URL.
    #[must_use]
    pub fn url(&self) -> String {
        format!("{}{}", self.server, self.key)
    }
}

/// A channel's HLS playlist, `<server_url>/memfs/<channel>.m3u8`, as the
/// Restreamer player loads it. Only exists while the channel is live.
#[must_use]
pub fn hls_url(server_url: &Url, channel: ChannelId) -> Url {
    let mut url = server_url.clone();
    url.set_query(None);
    url.set_fragment(None);
    // HTTP(S) URLs can always be a base, so this succeeds for any server URL.
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty()
            .extend(["memfs", &format!("{channel}.m3u8")]);
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel() -> ChannelId {
        ChannelId::parse("c08c2fe3-a42b-4716-b564-eb2c35c7360f").unwrap()
    }

    fn rtmp(app: &str, token: &str) -> RtmpConfig {
        RtmpConfig {
            enable: true,
            address: ":1935".into(),
            address_tls: ":1936".into(),
            app: app.into(),
            token: token.into(),
            ..RtmpConfig::default()
        }
    }

    #[test]
    fn default_app_matches_the_restreamer_ui() {
        let url = Url::parse("http://restreamer.example:8080").unwrap();
        let target = PublishTarget::rtmp(&url, &rtmp("/", "abc123"), channel()).unwrap();
        assert_eq!(target.server, "rtmp://restreamer.example:1935/");
        assert_eq!(
            target.key,
            "c08c2fe3-a42b-4716-b564-eb2c35c7360f.stream?token=abc123"
        );
    }

    #[test]
    fn custom_app_and_no_token() {
        let url = Url::parse("https://restreamer.example/").unwrap();
        let target = PublishTarget::rtmp(&url, &rtmp("live", ""), channel()).unwrap();
        assert_eq!(target.server, "rtmp://restreamer.example:1935/live/");
        assert_eq!(target.key, "c08c2fe3-a42b-4716-b564-eb2c35c7360f.stream");
    }

    #[test]
    fn token_is_encoded_like_encode_uri_component() {
        let url = Url::parse("http://192.0.2.10:8080").unwrap();
        let target = PublishTarget::rtmp(&url, &rtmp("/", "a b&c=d/é!"), channel()).unwrap();
        assert!(
            target.key.ends_with("?token=a%20b%26c%3Dd%2F%C3%A9!"),
            "{}",
            target.key
        );
    }

    #[test]
    fn ipv6_host_and_tls_only() {
        let url = Url::parse("http://[2001:db8::1]:8080").unwrap();
        let mut config = rtmp("/", "");
        config.enable = false;
        config.enable_tls = true;
        let target = PublishTarget::rtmp(&url, &config, channel()).unwrap();
        assert_eq!(target.server, "rtmps://[2001:db8::1]:1936/");
    }

    #[test]
    fn disabled_or_broken_rtmp_is_an_error() {
        let url = Url::parse("http://restreamer.example").unwrap();
        let mut config = rtmp("/", "");
        config.enable = false;
        assert!(matches!(
            PublishTarget::rtmp(&url, &config, channel()),
            Err(Error::RtmpDisabled)
        ));
        config = rtmp("/", "");
        config.address = "rtmp".into();
        assert!(matches!(
            PublishTarget::rtmp(&url, &config, channel()),
            Err(Error::InvalidRtmpAddress(_))
        ));
    }

    #[test]
    fn playback_urls() {
        let url = Url::parse("https://example.com/restreamer/?x=1").unwrap();
        assert_eq!(
            hls_url(&url, channel()).as_str(),
            "https://example.com/restreamer/memfs/c08c2fe3-a42b-4716-b564-eb2c35c7360f.m3u8"
        );
        let url = Url::parse("http://restreamer.example:8080").unwrap();
        let target = PublishTarget::rtmp(&url, &rtmp("/", "abc"), channel()).unwrap();
        assert_eq!(
            target.url(),
            "rtmp://restreamer.example:1935/c08c2fe3-a42b-4716-b564-eb2c35c7360f.stream?token=abc"
        );
    }

    #[test]
    fn debug_hides_the_key() {
        let url = Url::parse("http://restreamer.example").unwrap();
        let target = PublishTarget::rtmp(&url, &rtmp("/", "s3cr3t"), channel()).unwrap();
        assert!(!format!("{target:?}").contains("s3cr3t"));
    }
}
