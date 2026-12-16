//! Smoke for the A2A face: spawn `spina a2a` on a loopback port,
//! fetch the agent card, run one task round trip (message/send →
//! tasks/get), and probe the refusal shapes (malformed JSON,
//! malformed message, unknown method, cancel of a terminal and of
//! an unknown task). Half the checks are adversarial by design.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const BIND: &str = "127.0.0.1:18731";
const BIND2: &str = "127.0.0.1:18732";

fn http(bind: &str, method: &str, path: &str, body: Option<&str>) -> (u16, Value) {
    let mut stream = TcpStream::connect(bind).expect("connect to a2a server");
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let body = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nhost: {bind}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw);
    let status: u16 = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_text = text.split("\r\n\r\n").nth(1).unwrap_or("");
    let value: Value = serde_json::from_str(body_text).unwrap_or(Value::Null);
    (status, value)
}

fn rpc(bind: &str, method: &str, params: Value) -> Value {
    let frame = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let (status, reply) = http(bind, "POST", "/", Some(&frame.to_string()));
    assert_eq!(status, 200, "JSON-RPC rides HTTP 200, got {status}");
    reply
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn spawn_server(bind: &str) -> Server {
    let child = Command::new(env!("CARGO_BIN_EXE_spina"))
        .args(["a2a", bind])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn spina a2a");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if TcpStream::connect(bind).is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "a2a server did not start");
        std::thread::sleep(Duration::from_millis(100));
    }
    Server(child)
}

#[test]
fn a2a_card_and_task_round_trip() {
    let _server = spawn_server(BIND);

    // The card is served at the well-known path and names both faces.
    let (status, card) = http(BIND, "GET", "/.well-known/agent-card.json", None);
    assert_eq!(status, 200);
    assert_eq!(card["name"], "Spina");
    assert_eq!(card["supportedInterfaces"].as_array().unwrap().len(), 2);
    assert!(
        card["supportedInterfaces"][1]["url"]
            .as_str()
            .unwrap()
            .contains(BIND),
        "served card carries the live A2A URL"
    );

    // One task round trip: selftest as a task.
    let reply = rpc(
        BIND,
        "message/send",
        json!({"message": {"messageId": "m1", "role": "ROLE_USER", "parts": [
            {"data": {"tool": "selftest", "arguments": {}}}
        ]}}),
    );
    let task = &reply["result"];
    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED");
    assert_eq!(task["artifacts"][0]["name"], "selftest");
    assert_eq!(task["artifacts"][0]["parts"][0]["data"]["pass"], true);
    let task_id = task["id"].as_str().unwrap().to_string();

    let got = rpc(BIND, "tasks/get", json!({"id": task_id}));
    assert_eq!(got["result"]["id"], task_id);
    assert_eq!(got["result"]["status"]["state"], "TASK_STATE_COMPLETED");

    let list = rpc(BIND, "tasks/list", json!({}));
    assert_eq!(list["result"]["totalSize"], 1);
}

#[test]
fn a2a_refusals() {
    let _server = spawn_server(BIND2);

    // Malformed JSON body → parse error, server stays alive.
    let (status, reply) = http(BIND2, "POST", "/", Some("this is not json"));
    assert_eq!(status, 200);
    assert_eq!(reply["error"]["code"], -32700);

    // Malformed message (no messageId) → invalid params.
    let reply = rpc(
        BIND2,
        "message/send",
        json!({"message": {"role": "ROLE_USER", "parts": [{"text": "x"}]}}),
    );
    assert_eq!(reply["error"]["code"], -32602);

    // A well-formed message naming no operation → the task fails
    // with instructions (a domain refusal, not a protocol error).
    let reply = rpc(
        BIND2,
        "message/send",
        json!({"message": {"messageId": "m2", "role": "ROLE_USER", "parts": [{"text": "hello"}]}}),
    );
    assert_eq!(reply["result"]["status"]["state"], "TASK_STATE_FAILED");

    // A task naming an unknown tool fails with the typed payload.
    let reply = rpc(
        BIND2,
        "message/send",
        json!({"message": {"messageId": "m3", "role": "ROLE_USER", "parts": [
            {"data": {"tool": "nope", "arguments": {}}}
        ]}}),
    );
    assert_eq!(reply["result"]["status"]["state"], "TASK_STATE_FAILED");
    let text = reply["result"]["status"]["message"]["parts"][0]["text"]
        .as_str()
        .unwrap();
    assert!(text.contains("SPN-TOOL"), "typed failure payload: {text}");

    // Unknown method → method not found.
    let reply = rpc(BIND2, "message/stream", json!({}));
    assert_eq!(reply["error"]["code"], -32601);

    // Unknown task → not found; terminal task → not cancelable.
    let reply = rpc(BIND2, "tasks/get", json!({"id": "task-999999"}));
    assert_eq!(reply["error"]["code"], -32001);
    let sent = rpc(
        BIND2,
        "message/send",
        json!({"message": {"messageId": "m4", "role": "ROLE_USER", "parts": [
            {"data": {"tool": "selftest", "arguments": {}}}
        ]}}),
    );
    let reply = rpc(BIND2, "tasks/cancel", json!({"id": sent["result"]["id"]}));
    assert_eq!(reply["error"]["code"], -32002);

    // An unknown path is a plain 404.
    let (status, _) = http(BIND2, "GET", "/nope", None);
    assert_eq!(status, 404);
}
