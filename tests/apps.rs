//! The MCP Apps surface's protocol proof (SEP-1865).
//!
//! A scripted client drives the real binary over stdio through
//! two sessions against a fixture skeleton:
//! - Session A declares `io.modelcontextprotocol/ui` in its
//!   client capabilities: discover must advertise the extension
//!   back, the skeleton tree must be listable and readable as a
//!   `ui://` resource with the Apps MIME type once the fixture
//!   is inspected, and `inspect` must carry the
//!   `_meta.ui.resourceUri` link on its definition.
//! - Session B withholds the extension: `inspect` must still
//!   return the complete result as ordinary text, byte-identical
//!   to session A's — the App is an enhancement, never the only
//!   path.
//!
//! Plus adversarial reads: an unknown `ui://` URI is a typed
//! refusal, and a URI-less read is refused at the era guard.
//! (The markup-breakout case is a unit test in src/app.rs.)

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use rmcp::ServerHandler;
use serde_json::{json, Value};

use spina::app;
use spina::mcp::SpinaServer;

const PV: &str = "2026-07-28";

/// The fixture skeleton: two bones (root → tip), no slots, one
/// animation — the selftest's hand-authored control shape.
const FIXTURE_JSON: &str = r#"{
  "skeleton": { "spine": "4.2.38", "x": 0, "y": 0, "width": 100, "height": 50, "fps": 30 },
  "bones": [
    { "name": "root" },
    { "name": "tip", "parent": "root", "x": 10, "length": 50 }
  ],
  "slots": [],
  "animations": {
    "walk": {
      "bones": {
        "tip": { "rotate": [ { "time": 0, "value": 0 }, { "time": 1, "value": 90 } ] },
        "root": { "translate": [ { "time": 0, "x": 0, "y": 0 }, { "time": 1, "x": 10, "y": 20 } ] }
      }
    }
  }
}"#;

fn fixture_skeleton(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("spina-apps-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("fixture.json");
    std::fs::write(&path, FIXTURE_JSON).unwrap();
    path
}

fn meta(client_capabilities: Value) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": PV,
        "io.modelcontextprotocol/clientInfo": {"name": "spina-apps-test", "version": "1.0"},
        "io.modelcontextprotocol/clientCapabilities": client_capabilities
    })
}

fn ui_caps() -> Value {
    json!({"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}})
}

struct Client {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    next_id: i64,
}

impl Client {
    fn spawn() -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spina"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn spina mcp");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Client {
            child,
            stdin,
            rx,
            next_id: 0,
        }
    }

    fn request(&mut self, method: &str, params: Value, caps: &Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let mut params = params;
        params
            .as_object_mut()
            .unwrap()
            .insert("_meta".to_string(), meta(caps.clone()));
        let frame = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let mut line = serde_json::to_string(&frame).unwrap();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).unwrap();
        self.stdin.flush().unwrap();
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(30))
                .unwrap_or_else(|_| panic!("no response to {method} within 30s"));
            let frame: Value = serde_json::from_str(&line).expect("response is JSON");
            if frame["id"] == json!(id) {
                return frame;
            }
        }
    }

    fn discover(&mut self, caps: &Value) -> Value {
        let frame = self.request("server/discover", json!({}), caps);
        assert!(frame.get("result").is_some(), "discover failed: {frame}");
        frame["result"].clone()
    }

    fn inspect_text(&mut self, path: &std::path::Path, caps: &Value) -> String {
        let frame = self.request(
            "tools/call",
            json!({"name": "inspect", "arguments": {"path": path.to_str().unwrap()}}),
            caps,
        );
        let result = frame
            .get("result")
            .unwrap_or_else(|| panic!("no result: {frame}"));
        assert_ne!(
            result.get("isError").and_then(Value::as_bool),
            Some(true),
            "inspect errored: {frame}"
        );
        result["content"][0]["text"]
            .as_str()
            .expect("text content")
            .to_string()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

// ---------- validation half ----------

#[test]
fn capabilities_advertise_the_apps_extension() {
    let server = SpinaServer::new();
    let info = server.get_info();
    let caps = &info.capabilities;
    assert!(caps.tools.is_some(), "tools capability kept");
    assert!(caps.resources.is_some(), "resources capability added");
    let extensions = caps.extensions.as_ref().expect("extensions advertised");
    let ui = extensions
        .get(app::UI_EXTENSION_ID)
        .expect("Apps extension advertised");
    assert_eq!(ui["mimeTypes"], json!([app::APP_MIME_TYPE]));
}

#[test]
fn tree_renders_the_fixture_skeleton() {
    let path = fixture_skeleton("render");
    let html = app::render_tree(Some(path.to_str().unwrap()));
    assert!(html.contains("Skeleton tree"), "page title present");
    assert!(
        html.contains("\"name\":\"tip\""),
        "fixture bone in payload: {html}"
    );
    assert!(
        html.contains("\"bones\":2"),
        "census counts in payload: {html}"
    );
    assert!(
        !html.contains("src=\"http"),
        "no external resources: the CSP promise is kept by construction"
    );
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn apps_session_negotiates_fetches_and_falls_back() {
    let path = fixture_skeleton("proto");
    let caps_a = ui_caps();

    // Session A — the client declares the Apps extension.
    let mut a = Client::spawn();
    let discovered = a.discover(&caps_a);
    let extensions = &discovered["capabilities"]["extensions"];
    assert_eq!(
        extensions["io.modelcontextprotocol/ui"]["mimeTypes"],
        json!(["text/html;profile=mcp-app"]),
        "discover advertises the Apps extension: {discovered}"
    );
    assert!(
        discovered["capabilities"]["resources"].is_object(),
        "resources capability advertised"
    );

    let frame = a.request("tools/list", json!({}), &caps_a);
    let tools = frame["result"]["tools"].as_array().expect("tools array");
    let inspect_tool = tools
        .iter()
        .find(|t| t["name"] == "inspect")
        .expect("inspect served");
    assert_eq!(
        inspect_tool["_meta"]["ui"]["resourceUri"],
        app::TREE_URI,
        "the tool links its App resource"
    );

    let text_a = a.inspect_text(&path, &caps_a);
    assert!(
        text_a.contains("\"tip\""),
        "inspect returns the fixture: {text_a}"
    );

    let frame = a.request("resources/list", json!({}), &caps_a);
    let resources = frame["result"]["resources"]
        .as_array()
        .expect("resources array");
    assert_eq!(resources.len(), 1, "exactly the skeleton-tree resource");
    let resource = &resources[0];
    assert_eq!(resource["uri"], app::TREE_URI);
    assert_eq!(resource["mimeType"], app::APP_MIME_TYPE);
    assert_eq!(
        resource["_meta"]["ui"]["csp"]["connectDomains"],
        json!([]),
        "resource _meta.ui carries the no-external-origins CSP"
    );
    assert_eq!(
        resource["_meta"]["ui"]["permissions"],
        json!({}),
        "no host permissions requested"
    );

    let frame = a.request("resources/read", json!({"uri": app::TREE_URI}), &caps_a);
    let contents = frame["result"]["contents"]
        .as_array()
        .expect("contents array");
    assert_eq!(contents.len(), 1);
    assert_eq!(contents[0]["mimeType"], app::APP_MIME_TYPE);
    let html = contents[0]["text"].as_str().expect("html text");
    assert!(
        html.contains("\"name\":\"tip\""),
        "tree renders the inspected skeleton's live data"
    );
    assert!(
        html.contains("id=\"skeleton-data\""),
        "payload block present"
    );
    drop(a);

    // Session B — the client withholds the extension entirely.
    let mut b = Client::spawn();
    b.discover(&json!({}));
    let text_b = b.inspect_text(&path, &json!({}));
    assert_eq!(
        text_a, text_b,
        "the inspect text is byte-identical with and without the extension"
    );
    drop(b);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

// ---------- adversarial half ----------

#[test]
fn unknown_resource_read_is_a_typed_refusal() {
    let mut s = Client::spawn();
    s.discover(&json!({}));
    let frame = s.request(
        "resources/read",
        json!({"uri": "ui://spina/nope"}),
        &json!({}),
    );
    let error = frame.get("error").expect("error frame");
    assert_eq!(error["code"], -32602, "invalid params: {frame}");
    assert!(
        error["message"]
            .as_str()
            .unwrap_or("")
            .contains("unknown resource: ui://spina/nope"),
        "message names the refused URI: {frame}"
    );
    drop(s);
}

#[test]
fn read_without_uri_is_refused_at_the_guard() {
    let mut s = Client::spawn();
    s.discover(&json!({}));
    let frame = s.request("resources/read", json!({}), &json!({}));
    let error = frame.get("error").expect("error frame");
    assert_eq!(error["code"], -32602, "guard params error: {frame}");
    assert_eq!(error["message"], "resources/read requires a uri");
    drop(s);
}
