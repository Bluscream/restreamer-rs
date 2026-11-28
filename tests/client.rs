//! `Client` against a mock Core server: login, token refresh, re-login,
//! commands and error mapping.

// Test code: a failing unwrap is a failing test.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use mockito::{Matcher, Server, ServerGuard};
use restreamer::{Client, Command, Credentials, Error, ExecState, ProcessId, channels};

const CHANNEL: &str = "c08c2fe3-a42b-4716-b564-eb2c35c7360f";

fn client(server: &ServerGuard) -> Client {
    let credentials = Credentials {
        username: "admin".into(),
        password: "pa55word".into(),
    };
    Client::new(&server.url(), credentials, Duration::from_secs(5)).unwrap()
}

fn mock_login(server: &mut ServerGuard, access: &str) -> mockito::Mock {
    server
        .mock("POST", "/api/login")
        .match_body(Matcher::Json(
            serde_json::json!({"username": "admin", "password": "pa55word"}),
        ))
        .with_header("content-type", "application/json")
        .with_body(format!(
            r#"{{"access_token":"{access}","refresh_token":"refresh-1"}}"#
        ))
        .create()
}

fn process_list() -> String {
    serde_json::json!([
        {
            "id": format!("restreamer-ui:ingest:{CHANNEL}"),
            "reference": CHANNEL,
            "type": "ffmpeg",
            "created_at": 1_700_000_000,
            "state": {
                "order": "start", "exec": "running", "runtime_seconds": 42,
                "reconnect_seconds": -1, "last_logline": "",
                "progress": {"bitrate_kbit": 6012.3, "fps": 30.0, "drop": 1, "inputs": [], "outputs": []},
                "memory_bytes": 1, "cpu_usage": 2.5, "command": []
            },
            "metadata": {"restreamer-ui": {"meta": {"name": "OBS"}}}
        },
        {
            "id": "restreamer-ui:egress:rtmp:11111111-2222-4333-8444-555555555555",
            "reference": CHANNEL,
            "state": {"order": "start", "exec": "failed", "last_logline": "Connection refused"},
            "metadata": {"restreamer-ui": {"name": "Backup"}}
        }
    ])
    .to_string()
}

#[test]
fn logs_in_then_lists_processes() {
    let mut server = Server::new();
    let login = mock_login(&mut server, "access-1");
    let list = server
        .mock("GET", "/api/v3/process")
        .match_query(Matcher::UrlEncoded(
            "filter".into(),
            "state,metadata".into(),
        ))
        .match_header("authorization", "Bearer access-1")
        .with_body(process_list())
        .create();

    let mut client = client(&server);
    let channels = channels(&client.processes().unwrap());
    login.assert();
    list.assert();
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].name, "OBS");
    assert_eq!(channels[0].ingest.exec, ExecState::Running);
    assert_eq!(
        channels[0].egresses[0].status.last_logline,
        "Connection refused"
    );
}

#[test]
fn refreshes_an_expired_access_token_once() {
    let mut server = Server::new();
    let login = mock_login(&mut server, "old").expect(1);
    let expired = server
        .mock("GET", "/api/v3/process")
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer old")
        .with_status(401)
        .with_body(r#"{"code":401,"message":"Missing or invalid JWT token"}"#)
        .create();
    let refresh = server
        .mock("GET", "/api/login/refresh")
        .match_header("authorization", "Bearer refresh-1")
        .with_body(r#"{"access_token":"new"}"#)
        .create();
    let list = server
        .mock("GET", "/api/v3/process")
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer new")
        .with_body("[]")
        .create();

    let mut client = client(&server);
    assert!(client.processes().unwrap().is_empty());
    for mock in [login, expired, refresh, list] {
        mock.assert();
    }
}

#[test]
fn logs_in_again_when_the_refresh_token_expired() {
    let mut server = Server::new();
    let mut client = client(&server);
    let first = mock_login(&mut server, "old");
    client.login().unwrap();
    first.assert();
    first.remove();

    let expired = server
        .mock("PUT", Matcher::Any)
        .match_header("authorization", "Bearer old")
        .with_status(401)
        .create();
    let refresh = server
        .mock("GET", "/api/login/refresh")
        .with_status(401)
        .create();
    let second = mock_login(&mut server, "fresh");
    let command = server
        .mock(
            "PUT",
            format!("/api/v3/process/restreamer-ui:ingest:{CHANNEL}/command").as_str(),
        )
        .match_header("authorization", "Bearer fresh")
        .match_body(Matcher::Json(serde_json::json!({"command": "stop"})))
        .with_body(r#""OK""#)
        .create();

    let id = ProcessId::new(format!("restreamer-ui:ingest:{CHANNEL}"));
    client.command(&id, Command::Stop).unwrap();
    for mock in [expired, refresh, second, command] {
        mock.assert();
    }
}

#[test]
fn wrong_password_is_unauthorized() {
    let mut server = Server::new();
    let login = server
        .mock("POST", "/api/login")
        .with_status(401)
        .with_body(r#"{"code":401,"message":"Invalid username or password"}"#)
        .create();
    let mut client = client(&server);
    assert!(matches!(client.processes(), Err(Error::Unauthorized)));
    login.assert();
}

#[test]
fn unknown_process_reports_the_server_message() {
    let mut server = Server::new();
    mock_login(&mut server, "a");
    server
        .mock("PUT", Matcher::Any)
        .with_status(404)
        .with_body(r#"{"code":404,"message":"Unknown process ID","details":[]}"#)
        .create();
    let mut client = client(&server);
    let err = client
        .command(&ProcessId::new("gone"), Command::Start)
        .unwrap_err();
    assert!(
        matches!(&err, Error::Api { status: 404, message } if message == "Unknown process ID"),
        "{err:?}"
    );
}

#[test]
fn reads_rtmp_config_and_about() {
    let mut server = Server::new();
    mock_login(&mut server, "a");
    server
        .mock("GET", "/api/v3/config")
        .with_body(
            r#"{"created_at":"x","config":{"version":3,"rtmp":{"enable":true,"enable_tls":false,
            "address":":1935","address_tls":":1936","app":"/","token":"tok"}},"overrides":[]}"#,
        )
        .create();
    server
        .mock("GET", "/api")
        .with_body(r#"{"app":"datarhei-core","auths":["localjwt"],"version":{"number":"16.0.0"}}"#)
        .create();
    let mut client = client(&server);
    let rtmp = client.rtmp_config().unwrap();
    assert!(rtmp.enable);
    assert_eq!(rtmp.token, "tok");
    let about = client.about().unwrap();
    assert_eq!(about.app, "datarhei-core");
    assert_eq!(about.version.number, "16.0.0");
}

#[test]
fn unreachable_server_is_a_transport_error() {
    // Port 9 (discard) on loopback is closed in test environments.
    let mut client = Client::new(
        "http://127.0.0.1:9",
        Credentials::default(),
        Duration::from_secs(2),
    )
    .unwrap();
    assert!(matches!(client.about(), Err(Error::Transport(_))));
}
