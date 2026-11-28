# restreamer-rs

A blocking Rust client for [datarhei Restreamer](https://github.com/datarhei/restreamer) v2,
through the [Core v3 API](https://github.com/datarhei/core/blob/main/docs/swagger.json) it runs on.

- **`Client`**: JWT login (`POST /api/login`), automatic token refresh
  (`GET /api/login/refresh`) and re-login, the process list
  (`GET /api/v3/process?filter=state,metadata`), process commands
  (`PUT /api/v3/process/{id}/command`: start, stop, restart, reload) and the server's RTMP
  settings (`GET /api/v3/config`).
- **`channels()`**: groups Core processes the way the Restreamer UI does: channels with their
  ingest and snapshot processes and their egresses ("publications"), named from the UI's
  metadata.
- **`PublishTarget::rtmp()`**: the RTMP server URL and stream key an encoder (OBS's "Custom"
  service, ffmpeg, …) publishes into a channel with.
- **`hls_url()`** / **`PublishTarget::url()`**: a channel's HLS playlist and RTMP playback
  URL, for players such as OBS's Media Source.
- **`newly_failed()`**: egresses that started failing between two snapshots, for alerts.

Pure Rust (`ureq` + rustls), no system TLS library, so it cross-compiles easily. Every call
blocks for at most the configured timeout per request; in GUI applications run it on a worker
thread.

```rust
use std::time::Duration;
use restreamer::{Client, Command, Credentials, channels};

let credentials = Credentials { username: "admin".into(), password: "secret".into() };
let mut client = Client::new("http://restreamer.example:8080", credentials, Duration::from_secs(5))?;
for channel in channels(&client.processes()?) {
    println!("{}: {}", channel.name, channel.ingest.exec);
    for egress in &channel.egresses {
        println!("  {} → {}", egress.name, egress.status.exec);
    }
}
```

`cargo run --example status` prints the same with `RESTREAMER_URL`, `RESTREAMER_USER` and
`RESTREAMER_PASSWORD` from the environment. It only reads.

## How Restreamer maps onto Core

| Process | Id | `reference` | Name in `restreamer-ui` metadata |
| :--- | :--- | :--- | :--- |
| Channel ingest | `restreamer-ui:ingest:<channel uuid>` | channel uuid | `meta.name` |
| Channel snapshot | `restreamer-ui:ingest:<channel uuid>_snapshot` | channel uuid | — |
| Egress | `restreamer-ui:egress:<service>:<egress uuid>` | channel uuid | `name` |

An encoder publishes a channel to `rtmp://<host>:<port><app>` with the stream key
`<channel uuid>.stream?token=<token>` (port, app and token from the server's `rtmp` config;
no `?token=` when the token is empty).

Core v3 has no event stream for process state, so watch a server by polling
`Client::processes`.

## Status

Tested against datarhei Core 16.0.0 (Restreamer 2.x). Covers what a dashboard needs; creating
or editing processes is not implemented.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo doc --no-deps
```

The tests run against a local mock server (`mockito`); none touch a real Restreamer.

## License

MIT OR Apache-2.0, at your option.
