//! Pair and talk to the real listener, for tests here and in the terminal front-end.

use super::*;
use serde_json::{Value, json};
use std::io::{Read as _, Write as _};
use std::net::TcpStream;

pub(super) struct Reply {
    pub(super) status: u16,
    pub(super) headers: String,
    pub(super) body: String,
}

impl Reply {
    pub(super) fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON browser response")
    }
}

pub(super) fn exchange(handle: &CompanionHandle, request: &[u8]) -> Reply {
    let mut socket = TcpStream::connect_timeout(&handle.address, Duration::from_secs(5)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    socket.write_all(request).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .expect("complete HTTP response");
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    Reply {
        status,
        headers: headers.to_string(),
        body: body.to_string(),
    }
}

pub(super) fn post(
    handle: &CompanionHandle,
    path: &str,
    credential: Option<&str>,
    body: Value,
) -> Reply {
    let body = body.to_string();
    let authorization = credential.map_or_else(String::new, |credential| {
        format!("Authorization: Bearer {credential}\r\n")
    });
    exchange(
        handle,
        format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nOrigin: http://{}\r\nContent-Type: application/json\r\nSec-Fetch-Site: same-origin\r\n{authorization}Content-Length: {}\r\n\r\n{body}",
            handle.address, handle.address, body.len(),
        ).as_bytes(),
    )
}

pub(super) fn server(max_viewers: usize) -> (CompanionServer, CompanionHandle) {
    let server = CompanionServer::start(WebRemoteSettings {
        port: 0,
        max_viewers,
        ..WebRemoteSettings::default()
    })
    .unwrap();
    let handle = server.handle();
    handle.publish(
        "private-session-A".to_string(),
        r#"{"name":"Fixture session","model":"fixture","messages":[],"omitted":false}"#.to_string(),
    );
    handle.set_busy(false);
    (server, handle)
}

pub(super) fn token(handle: &CompanionHandle, kind: TokenKind) -> String {
    handle
        .pairing_url(kind)
        .unwrap()
        .split_once("#token=")
        .unwrap()
        .1
        .to_string()
}

pub(super) fn pair(handle: &CompanionHandle, kind: TokenKind) -> String {
    let reply = post(
        handle,
        "/api/pair",
        None,
        json!({"token": token(handle, kind)}),
    );
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()["credential"].as_str().unwrap().to_string()
}

pub(super) fn snapshot(handle: &CompanionHandle, credential: &str) -> Value {
    let reply = post(
        handle,
        "/api/snapshot",
        Some(credential),
        json!({"after":0}),
    );
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

pub(super) fn delivered_proposal(handle: &CompanionHandle, text: &str) -> PromptProposal {
    let credential = pair(handle, TokenKind::Steer);
    let current = snapshot(handle, &credential);
    assert_eq!(current["ready"], true);
    assert_eq!(current["busy"], false);
    let reply = post(
        handle,
        "/api/proposal",
        Some(&credential),
        json!({
            "generation": current["generation"], "text": text,
        }),
    );
    assert_eq!(reply.status, 202, "{}", reply.body);
    handle
        .take_proposal()
        .expect("HTTP proposal delivered once")
}
