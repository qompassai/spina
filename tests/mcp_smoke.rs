//! Fleet smoke for the MCP face, as an integration test: spawn
//! `spina mcp`, speak the modern era over stdio, and check the
//! guard's refusals, the discover handshake, the tool list against
//! the CLI and the generated card, and real tool calls.
//!
//! The battery carries a verifier-owned sentinel pair: a must-pass
//! control (a census check with the fixture's true values) and a
//! must-fail control (the same check with a false expectation).
//! The suite is valid only if the must-pass passes AND the
//! must-fail is recorded as failed — a harness that reports the
//! must-fail as passed is itself broken, and `Battery::verdict`
//! says INVALID, failing this test.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

const PV: &str = "2026-07-28";

fn meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": PV,
        "io.modelcontextprotocol/clientInfo": {"name": "spina-test", "version": "1.0"},
        "io.modelcontextprotocol/clientCapabilities": {}
    })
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

    fn send_raw(&mut self, text: &str) {
        self.stdin.write_all(text.as_bytes()).unwrap();
        self.stdin.write_all(b"\n").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let mut params = params;
        params
            .as_object_mut()
            .unwrap()
            .insert("_meta".to_string(), meta());
        self.send_raw(
            &serde_json::to_string(
                &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
            )
            .unwrap(),
        );
        self.await_id(id)
    }

    fn next_frame(&mut self) -> Value {
        let line = self
            .rx
            .recv_timeout(Duration::from_secs(30))
            .expect("server frame within 30s");
        serde_json::from_str(&line).expect("frame is JSON")
    }

    fn await_id(&mut self, id: i64) -> Value {
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(30))
                .expect("server response within 30s");
            let frame: Value = serde_json::from_str(&line).expect("response is JSON");
            if frame["id"] == json!(id) {
                return frame;
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn fixture_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("spina-mcp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("mini.json"),
        r#"{"skeleton":{"spine":"4.2.38"},"bones":[{"name":"root"}]}"#,
    )
    .unwrap();
    dir
}

fn tool_result_text(frame: &Value) -> String {
    frame["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One battery entry.
struct Entry {
    name: String,
    passed: bool,
    sentinel: Option<bool>, // Some(true) = must-pass, Some(false) = must-fail
}

struct Battery {
    entries: Vec<Entry>,
}

impl Battery {
    fn check(&mut self, name: &str, passed: bool) {
        self.entries.push(Entry {
            name: name.to_string(),
            passed,
            sentinel: None,
        });
    }
    fn sentinel(&mut self, name: &str, must_pass: bool, passed: bool) {
        self.entries.push(Entry {
            name: name.to_string(),
            passed,
            sentinel: Some(must_pass),
        });
    }
    /// Valid iff every real check passed, the must-pass sentinel
    /// passed, and the must-fail sentinel was recorded as failed.
    fn verdict(&self) -> Result<(), String> {
        for e in &self.entries {
            match e.sentinel {
                None if !e.passed => {
                    return Err(format!("check failed: {}", e.name));
                }
                Some(true) if !e.passed => {
                    return Err(format!("INVALID: must-pass sentinel failed: {}", e.name));
                }
                Some(false) if e.passed => {
                    return Err(format!(
                        "INVALID: must-fail sentinel was reported as passed: {}",
                        e.name
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[test]
fn battery_verdict_logic_catches_a_dishonest_harness() {
    let mut honest = Battery { entries: vec![] };
    honest.check("real", true);
    honest.sentinel("s-pass", true, true);
    honest.sentinel("s-fail", false, false);
    assert!(honest.verdict().is_ok());

    let mut dishonest = Battery { entries: vec![] };
    dishonest.check("real", true);
    dishonest.sentinel("s-pass", true, true);
    dishonest.sentinel("s-fail", false, true); // reported as passed
    assert!(dishonest.verdict().is_err());
}

#[test]
fn mcp_fleet_smoke() {
    let dir = fixture_dir();
    let fixture = dir.join("mini.json").to_string_lossy().to_string();
    let mut b = Battery { entries: vec![] };

    // Lifecycle contract (rmcp 3.8, verified against its dispatch):
    // ping is answered only before the lifecycle is selected; in
    // the modern lifecycle it is method-not-found by design. A
    // fresh connection's first-frame ping gets an empty result.
    let mut pre = Client::spawn();
    let resp = pre.request("ping", json!({}));
    b.check("pre_init_ping_answers_empty", resp["result"] == json!({}));
    drop(pre);

    let mut c = Client::spawn();

    // Era guard: a legacy initialize is refused with -32022, and
    // the connection stays up for modern frames afterwards.
    let resp = c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "legacy", "version": "0"}}),
    );
    b.check("initialize_refused_-32022", resp["error"]["code"] == json!(-32022));
    b.check(
        "initialize_refusal_names_supported",
        resp["error"]["data"]["supported"] == json!([PV]),
    );

    // Framing: garbage is a parse error with id null; a non-object
    // is an invalid request; an unknown method is method-not-found.
    c.send_raw("this is not json");
    let resp = c.next_frame();
    b.check(
        "garbage_is_parse_error",
        resp["error"]["code"] == json!(-32700) && resp["id"] == Value::Null,
    );
    c.send_raw("[1,2,3]");
    let resp = c.next_frame();
    b.check(
        "non_object_is_invalid_request",
        resp["error"]["code"] == json!(-32600),
    );
    // A genuinely unknown method is method-not-found. (Before
    // the empty-list hygiene cure, `prompts/list` stood in here;
    // it now answers an empty list, checked below.)
    let resp = c.request("bogus/method", json!({}));
    b.check(
        "unknown_method_is_method_not_found",
        resp["error"]["code"] == json!(-32601),
    );

    // Empty-list hygiene: neither surface exists, both answer
    // empty lists instead of -32601.
    let resp = c.request("prompts/list", json!({}));
    b.check(
        "prompts_list_answers_empty",
        resp["result"]["prompts"] == json!([]),
    );
    let resp = c.request("resources/templates/list", json!({}));
    b.check(
        "resource_templates_list_answers_empty",
        resp["result"]["resourceTemplates"] == json!([]),
    );

    // Discover names the modern era.
    let resp = c.request("server/discover", json!({}));
    b.check(
        "discover_names_modern_era",
        resp["result"].to_string().contains(PV),
    );

    b.check(
        "discover_carries_instructions",
        resp["result"]["instructions"]
            .as_str()
            .map(|s| s.chars().count() == 1457 && s.starts_with("Inspect before you transcode"))
            .unwrap_or(false),
    );

    // tools/list matches the CLI's tools-list and the card.
    let resp = c.request("tools/list", json!({}));
    let mut wire_names: Vec<String> = resp["result"]["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    wire_names.sort();
    let mut want: Vec<String> = spina::mcp::TOOL_NAMES.iter().copied().map(str::to_string).collect();
    want.sort();
    b.check("tools_list_matches_surface_of_record", wire_names == want);
    b.check(
        "every_tool_declares_output_schema",
        resp["result"]["tools"]
            .as_array()
            .map(|tools| {
                tools.len() == 7 && tools.iter().all(|t| t["outputSchema"]["type"].is_string())
            })
            .unwrap_or(false),
    );
    b.check(
        "transcode_is_annotated_destructive",
        resp["result"]["tools"]
            .as_array()
            .map(|tools| {
                tools
                    .iter()
                    .find(|t| t["name"] == json!("transcode"))
                    .map(|t| {
                        t["annotations"]["destructiveHint"] == json!(true)
                            && t["annotations"]["idempotentHint"] == json!(true)
                            && t["annotations"]["readOnlyHint"] == json!(false)
                    })
                    .unwrap_or(false)
            })
            .unwrap_or(false),
    );

    let cli = Command::new(env!("CARGO_BIN_EXE_spina"))
        .arg("tools-list")
        .output()
        .unwrap();
    let cli_list: Value = serde_json::from_slice(&cli.stdout).unwrap();
    let mut cli_names: Vec<String> = cli_list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    cli_names.sort();
    b.check("tools_list_matches_cli", wire_names == cli_names);

    let card_out = Command::new(env!("CARGO_BIN_EXE_spina"))
        .arg("card")
        .output()
        .unwrap();
    let card: Value = serde_json::from_slice(&card_out.stdout).unwrap();
    let mut card_tools: Vec<String> = Vec::new();
    for skill in card["skills"].as_array().unwrap() {
        for t in skill["tools"].as_array().unwrap() {
            card_tools.push(t.as_str().unwrap().to_string());
        }
    }
    card_tools.sort();
    b.check("card_covers_exactly_the_live_tools", card_tools == want);
    b.check(
        "card_is_not_pending",
        !card.to_string().contains("\"pending\""),
    );

    // A real call: selftest passes end to end.
    let resp = c.request(
        "tools/call",
        json!({"name": "selftest", "arguments": {}}),
    );
    let text = tool_result_text(&resp);
    let payload: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    b.check(
        "selftest_tool_passes",
        payload["pass"] == json!(true) && payload["failures"] == json!(0),
    );

    b.check(
        "selftest_returns_structured_content_matching_text",
        resp["result"]["structuredContent"] == payload,
    );

    // Sentinel pair, run through the same call path: the census
    // check with the fixture's true values must pass; the same
    // check with a false expectation must be recorded as failed.
    let census_check = |client: &mut Client, want_bones: i64| -> bool {
        let resp = client.request(
            "tools/call",
            json!({"name": "census", "arguments": {"paths": [fixture.clone()]}}),
        );
        let text = tool_result_text(&resp);
        let rows: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        rows[0]["ok"] == json!(true) && rows[0]["bones"] == json!(want_bones)
    };
    let pass_ok = census_check(&mut c, 1);
    b.sentinel("sentinel_must_pass_census_true_values", true, pass_ok);
    let fail_ok = census_check(&mut c, 999);
    b.sentinel("sentinel_must_fail_census_false_values", false, fail_ok);

    // Adversarial: unknown tool is a protocol error; a malformed
    // call is a typed isError result, not a crash.
    let resp = c.request(
        "tools/call",
        json!({"name": "nope", "arguments": {}}),
    );
    b.check(
        "unknown_tool_is_invalid_params",
        resp["error"]["code"] == json!(-32602),
    );
    let resp = c.request("tools/call", json!({"name": "census", "arguments": {}}));
    let text = tool_result_text(&resp);
    b.check(
        "missing_argument_is_typed_error",
        resp["result"]["isError"] == json!(true) && text.contains("SPN-ARG"),
    );

    // A notification is dropped, never executed: send one, then a
    // request with a known id read via next_frame (not await_id,
    // which would skip a stray frame and hide the evidence). The
    // very next frame must carry the follow-up request's id.
    c.send_raw(
        &serde_json::to_string(
            &json!({"jsonrpc": "2.0", "method": "tools/call",
                    "params": {"name": "selftest", "arguments": {}}}),
        )
        .unwrap(),
    );
    c.send_raw(
        &serde_json::to_string(
            &json!({"jsonrpc": "2.0", "id": 424242, "method": "tools/list",
                    "params": {"_meta": meta()}}),
        )
        .unwrap(),
    );
    let frame = c.next_frame();
    b.check(
        "notification_dropped_no_frame_emitted",
        frame["id"] == json!(424242) && frame["result"]["tools"].is_array(),
    );

    b.verdict().unwrap();
}
