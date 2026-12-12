//! The MCP face: an rmcp server (fleet pin, modern era only —
//! protocol 2026-07-28) whose tools are the spina operations.
//!
//! `initialize` is refused at the stdio front door by the era guard
//! (src/guard.rs) with the typed `-32022` error; the handler pins
//! the same era. Domain failures return as `isError` results
//! carrying the typed payload `{"error":{"code","message"}}`; an
//! unknown tool is a protocol error (`-32602`). Dispatch is shared
//! with the A2A face (src/a2a.rs calls [`dispatch`]) — one
//! implementation of every operation, per the dual-usability
//! doctrine.
//!
//! The MCP Apps surface (SEP-1865, src/app.rs) rides this
//! handler: the capabilities advertise
//! `io.modelcontextprotocol/ui` and enable resources, `inspect`
//! links the skeleton-tree App resource from its definition, and
//! the tree renders at read time from a fresh inspect + census
//! of the session's current skeleton. The tools' text results
//! are unchanged — the App is an enhancement, never the only
//! path to the data.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ExtensionCapabilities,
    Implementation, InitializeResult, ListPromptsResult, ListResourceTemplatesResult,
    ListResourcesResult, ListToolsResult, PaginatedRequestParams, ProtocolVersion,
    ReadResourceRequestParams, ReadResourceResult, ResourceContents, ServerCapabilities, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::app;
use crate::guard;
use crate::ops;

/// The server instructions (capability doc §1, wired verbatim):
/// inspect-before-transcode, the `outdir` overwrite warning, which
/// calls move the Apps tree's current skeleton, and the SPN-*
/// refusal semantics.
pub const INSTRUCTIONS: &str = "Inspect before you transcode: census or inspect the skeleton first, and transcode only to a fresh or deliberately reused outdir — transcode overwrites rig.json, clips, and summary.json there.\nSpina is the clean-room Spine skeleton transcoder. It reads Spine .skel and .json skeletons (3.6-4.3) by filesystem path and emits the estate rig format plus torogao-motion-clip/2 clips; every tool is path-addressed and all arguments are required exactly as tools/list declares them.\nCall census for a cheap per-file census (a file that refuses to parse returns its typed refusal in its row), inspect for full structure, verify for verifier-clause checks, and selftest for the positive controls. Call oracle only with a teardown dump text, and compare only with a transcode outroot and a Spine-editor oracle directory.\nThe Apps skeleton tree renders the session's most recently inspected skeleton — or the last file census read cleanly; inspect updates it, transcode, verify, oracle, compare, and selftest do not. Read the tree as a view only; the same data is in inspect and census text.\nIf the question is not about a Spine skeleton file on disk, do not call spina at all.\nRead every failure by its SPN-* code — SPN-ARG, SPN-READ-…, SPN-IO, SPN-TIMEOUT — carried as {\"error\":{\"code\",\"message\"}} in an isError result, and stop: a refusal is the reader or gate working, not an error to route around. Never invent a path, version, or bone name a tool did not return.";

/// Per-call execution bound. Tools are local file I/O, but a census
/// over a whole corpus directory may take a while.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);

/// The tool names, in brief order.
pub const TOOL_NAMES: [&str; 7] = [
    "census",
    "inspect",
    "transcode",
    "verify",
    "oracle",
    "compare",
    "selftest",
];

/// A typed tool failure: an estate error code plus a message.
pub struct ToolError {
    pub code: String,
    pub message: String,
}

impl ToolError {
    fn arg(message: impl Into<String>) -> Self {
        ToolError {
            code: "SPN-ARG".to_string(),
            message: message.into(),
        }
    }
    fn op(e: String) -> Self {
        // Reader/IO failures already carry their SPN-* code as a
        // prefix ("SPN-READ-…: detail"); split it back out so the
        // payload's code field is the typed code, not prose.
        match e.split_once(": ") {
            Some((code, rest)) if code.starts_with("SPN-") => ToolError {
                code: code.to_string(),
                message: rest.to_string(),
            },
            _ => ToolError {
                code: "SPN-OP".to_string(),
                message: e,
            },
        }
    }
    pub fn to_payload(&self) -> String {
        json!({"error": {"code": self.code, "message": self.message}}).to_string()
    }
}

fn req_str(args: &Value, key: &str) -> Result<String, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ToolError::arg(format!("argument `{key}` is required and must be a string")))
}

/// Dispatch one tool call to the shared operations. Used by the
/// rmcp handler below and by the A2A face; the TUI and CLI call
/// `ops` directly. All three routes run the same code.
pub fn dispatch(name: &str, args: &Value) -> Result<Value, ToolError> {
    match name {
        "census" => {
            let paths = args
                .get("paths")
                .and_then(Value::as_array)
                .ok_or_else(|| ToolError::arg("argument `paths` is required and must be an array"))?;
            let mut rows = Vec::with_capacity(paths.len());
            for p in paths {
                let p = p
                    .as_str()
                    .ok_or_else(|| ToolError::arg("every entry of `paths` must be a string"))?;
                rows.push(ops::census_one(p));
            }
            Ok(Value::Array(rows))
        }
        "inspect" => {
            let path = req_str(args, "path")?;
            ops::inspect_file(&path).map_err(ToolError::op)
        }
        "transcode" => {
            let path = req_str(args, "path")?;
            let outdir = req_str(args, "outdir")?;
            ops::transcode_file(&path, &outdir).map_err(ToolError::op)
        }
        "verify" => {
            let path = req_str(args, "path")?;
            ops::verify_file(&path).map_err(ToolError::op)
        }
        "oracle" => {
            let path = req_str(args, "path")?;
            let dump = req_str(args, "dump")?;
            ops::oracle_file(&path, &dump).map_err(ToolError::op)
        }
        "compare" => {
            let outroot = req_str(args, "outroot")?;
            let oracle_dir = req_str(args, "oracle_dir")?;
            ops::compare_dirs(&outroot, &oracle_dir).map_err(ToolError::op)
        }
        "selftest" => {
            let reports = ops::run_selftest();
            let failures = reports.iter().filter(|r| !r.ok).count();
            Ok(json!({
                "checks": reports
                    .iter()
                    .map(|r| json!({"name": r.name, "ok": r.ok, "detail": r.detail}))
                    .collect::<Vec<_>>(),
                "failures": failures,
                "pass": failures == 0
            }))
        }
        _ => Err(ToolError {
            code: "SPN-TOOL".to_string(),
            message: format!("unknown tool: {name}"),
        }),
    }
}

/// One tool's static contract: (name, description, input schema,
/// output schema, (readOnly, destructive, idempotent)). Output
/// schemas are pinned from the actual `ops` return values.
type Spec = (&'static str, &'static str, Value, Value, (bool, bool, bool));

const READ: (bool, bool, bool) = (true, false, true);

/// The `inspect` output schema, composed from fragments: one
/// flat `json!` for the whole shape exceeds the macro recursion
/// limit. Pinned from `ops::inspect_file`'s return value.
fn inspect_output_schema() -> Value {
    let bone = json!({"type": "object", "properties": {"name": {"type": "string"}, "parent": {"type": ["string", "null"]}, "x": {"type": "number"}, "y": {"type": "number"}, "rotation": {"type": "number"}, "scaleX": {"type": "number"}, "scaleY": {"type": "number"}, "shearX": {"type": "number"}, "shearY": {"type": "number"}, "length": {"type": "number"}}, "required": ["name"]});
    let slot = json!({"type": "object", "properties": {"name": {"type": "string"}, "bone": {"type": "string"}, "attachment": {"type": ["string", "null"]}}, "required": ["name", "bone"]});
    let skin = json!({"type": "object", "properties": {"name": {"type": "string"}, "attachments": {"type": "array", "items": {"type": "object", "properties": {"slot": {"type": "string"}, "placeholder": {"type": "string"}, "name": {"type": "string"}, "type": {"type": "string"}, "sequence": {"type": ["object", "null"], "properties": {"count": {"type": "integer"}, "start": {"type": "integer"}, "digits": {"type": ["integer", "null"]}, "setup": {"type": ["integer", "null"]}}}}}}}, "required": ["name"]});
    let anim = json!({"type": "object", "properties": {"name": {"type": "string"}, "duration": {"type": "number"}, "boneTimelines": {"type": "integer"}, "slotTimelines": {"type": "integer"}, "ikTimelines": {"type": "integer"}, "transformTimelines": {"type": "integer"}, "pathTimelines": {"type": "integer"}, "physicsTimelines": {"type": "integer"}, "sliderTimelines": {"type": "integer"}, "deformTimelines": {"type": "integer"}, "sequenceTimelines": {"type": "integer"}, "drawOrderKeys": {"type": "integer"}, "eventKeys": {"type": "integer"}}, "required": ["name"]});
    json!({"type": "object", "properties": {"file": {"type": "string"}, "bytes": {"type": "integer"}, "sha256": {"type": "string"}, "version": {"type": "string"}, "hash": {"type": "string"}, "x": {"type": "number"}, "y": {"type": "number"}, "width": {"type": "number"}, "height": {"type": "number"}, "fps": {"type": "number"}, "referenceScale": {"type": "number"}, "bones": {"type": "array", "items": bone}, "slots": {"type": "array", "items": slot}, "skins": {"type": "array", "items": skin}, "ik": {"type": "array", "items": {"type": "string"}}, "transform": {"type": "array", "items": {"type": "string"}}, "path": {"type": "array", "items": {"type": "string"}}, "physics": {"type": "array", "items": {"type": "string"}}, "slider": {"type": "array", "items": {"type": "string"}}, "events": {"type": "array", "items": {"type": "string"}}, "animations": {"type": "array", "items": anim}}, "required": ["file", "bytes", "sha256", "version", "bones", "slots", "skins", "animations"]})
}

fn tool_specs() -> Vec<Spec> {
    let path = json!({"type": "string", "minLength": 1});
    vec![
        (
            "census",
            "Per-file read census of Spine skeleton files (.skel binary or .json): byte size, sha256, version, and counts of bones, slots, skins, animations, constraints, and events, plus animation names. A file that refuses to parse returns its typed refusal in its row instead of failing the call.",
            json!({"type": "object", "properties": {
                "paths": {"type": "array", "minItems": 1, "items": path}},
                "required": ["paths"]}),
            json!({"type": "array", "items": {"type": "object", "properties": {"file": {"type": "string"}, "ok": {"type": "boolean"}, "bytes": {"type": "integer"}, "sha256": {"type": "string"}, "version": {"type": "string"}, "fps": {"type": "number"}, "bones": {"type": "integer"}, "slots": {"type": "integer"}, "skins": {"type": "integer"}, "animations": {"type": "integer"}, "ik": {"type": "integer"}, "transform": {"type": "integer"}, "slider": {"type": "integer"}, "path": {"type": "integer"}, "physics": {"type": "integer"}, "events": {"type": "integer"}, "animNames": {"type": "array", "items": {"type": "string"}}, "error": {"type": "string"}}, "required": ["file", "ok"]}}),
            READ,
        ),
        (
            "inspect",
            "Detailed structural inspection of one skeleton file: header (version, bounds, fps), bones with parents and setup transforms, slots, skins with attachment kinds and sequence blocks, constraint names, event names, and a per-animation timeline census.",
            json!({"type": "object", "properties": {"path": path}, "required": ["path"]}),
            inspect_output_schema(),
            READ,
        ),
        (
            "transcode",
            "Transcode one skeleton file into the estate rig format plus torogao-motion-clip/2 clips: writes rig.json, clips/<anim>.clip.json and .sidecar.json, and summary.json under outdir, and returns the summary (rig hash, per-animation channels and typed losses).",
            json!({"type": "object", "properties": {"path": path, "outdir": path},
                "required": ["path", "outdir"]}),
            json!({"type": "object", "properties": {"file": {"type": "string"}, "sha256": {"type": "string"}, "version": {"type": "string"}, "rigHash": {"type": "string"}, "bones": {"type": "integer"}, "slots": {"type": "integer"}, "animations": {"type": "array", "items": {"type": "object", "properties": {"animation": {"type": "string"}, "channels": {"type": "integer"}, "losses": {"type": "array", "items": {"type": "object", "properties": {"code": {"type": "string"}}}}}, "required": ["animation", "channels", "losses"]}}}, "required": ["file", "sha256", "version", "rigHash", "bones", "slots", "animations"]}),
            (false, true, true),
        ),
        (
            "verify",
            "Verifier-clause checks on one skeleton file: FK keyframe agreement, deform agreement, and bake consistency, reported per animation with check counts and max errors.",
            json!({"type": "object", "properties": {"path": path}, "required": ["path"]}),
            json!({"type": "object", "properties": {"version": {"type": "string"}, "bones": {"type": "integer"}, "slots": {"type": "integer"}, "animations": {"type": "array", "items": {"type": "object", "properties": {"animation": {"type": "string"}, "fkChecks": {"type": "integer"}, "fkMaxErr": {"type": "number"}, "fkSkippedBones": {"type": "integer"}, "deformChecks": {"type": "integer"}, "deformMaxErr": {"type": "number"}, "deformTimelines": {"type": "integer"}, "deformKeyframes": {"type": "integer"}, "bakeMaxPosErr": {"type": "number"}}, "required": ["animation"]}}}, "required": ["version", "bones", "slots", "animations"]}),
            READ,
        ),
        (
            "oracle",
            "Independent-oracle comparison: every parsed bone name of the skeleton must appear in the teardown dump text, in skeleton order. Returns the ordered match count and the missing names.",
            json!({"type": "object", "properties": {"path": path, "dump": path},
                "required": ["path", "dump"]}),
            json!({"type": "object", "properties": {"file": {"type": "string"}, "bones": {"type": "integer"}, "orderedNameMatches": {"type": "integer"}, "missing": {"type": "array", "items": {"type": "string"}}}, "required": ["file", "bones", "orderedNameMatches", "missing"]}),
            READ,
        ),
        (
            "compare",
            "The gate_compare surface: score a transcode output tree (outroot/<name>/{rig.json, clips/*.sidecar.json, summary.json}) against an oracle directory of Spine-editor JSON exports (oracle_dir/<name>.json) — physics field matches at 2e-4 tolerance, sequence attachment matches, sidecar timeline key counts, and PHYSICS_NOT_BAKED losses.",
            json!({"type": "object", "properties": {"outroot": path, "oracle_dir": path},
                "required": ["outroot", "oracle_dir"]}),
            json!({"type": "object", "properties": {"phys_fields_match": {"type": "integer"}, "phys_fields_mismatch": {"type": "integer"}, "phys_fields_oracle": {"type": "integer"}, "seq_att_match": {"type": "integer"}, "seq_att_mismatch": {"type": "integer"}, "seq_att_found": {"type": "integer"}, "phys_tl_keys": {"type": "integer"}, "seq_tl_keys": {"type": "integer"}, "files": {"type": "integer"}, "phys_not_baked": {"type": "integer"}}, "required": ["phys_fields_match", "phys_fields_mismatch", "phys_fields_oracle", "seq_att_match", "seq_att_mismatch", "seq_att_found", "phys_tl_keys", "seq_tl_keys", "files", "phys_not_baked"]}),
            READ,
        ),
        (
            "selftest",
            "Run the verifier-clause positive controls (hand-authored JSON and hand-constructed binary fixtures with known values, twin-run determinism, refusal controls) and return every check's outcome. Takes no arguments.",
            json!({"type": "object", "properties": {}}),
            json!({"type": "object", "properties": {"checks": {"type": "array", "items": {"type": "object", "properties": {"name": {"type": "string"}, "ok": {"type": "boolean"}, "detail": {"type": "string"}}, "required": ["name", "ok", "detail"]}}, "failures": {"type": "integer"}, "pass": {"type": "boolean"}}, "required": ["checks", "failures", "pass"]}),
            READ,
        ),
    ]
}

fn tool_definitions() -> Vec<Tool> {
    tool_specs()
        .into_iter()
        .map(
            |(name, description, schema, output_schema, (read_only, destructive, idempotent))| {
                let Value::Object(map) = schema else {
                    unreachable!("tool schemas are objects");
                };
                let Value::Object(output_map) = output_schema else {
                    unreachable!("tool output schemas are objects");
                };
                let annotations = ToolAnnotations::from_raw(
                    None,
                    Some(read_only),
                    Some(destructive),
                    Some(idempotent),
                    Some(false),
                );
                let mut tool = Tool::new(name, description, map)
                    .with_annotations(annotations)
                    .with_raw_output_schema(std::sync::Arc::new(output_map));
                if name == "inspect" {
                    // SEP-1865 resource discovery: hosts read the
                    // App link from the tool definition (tools/list).
                    tool.meta = Some(app::tool_ui_meta());
                }
                tool
            },
        )
        .collect()
}

/// The `tools/list` payload as JSON (for the card generator,
/// measurement, and tests).
pub fn tools_list_json() -> Value {
    json!({"tools": serde_json::to_value(tool_definitions()).unwrap_or(Value::Null)})
}

fn render(result: Result<Value, ToolError>) -> CallToolResult {
    match result {
        // Success carries the handler's structured Value twice:
        // as the text block (unchanged bytes) and as
        // `structuredContent`, matching the declared outputSchema.
        // Failures stay text-only isError results, by design.
        Ok(value) => CallToolResult::structured(value),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e.to_payload())]),
    }
}

pub struct SpinaServer {
    /// The session's current skeleton: the path most recently
    /// inspected (or last successfully censused) through this
    /// server. The skeleton-tree App renders this file, re-read
    /// fresh at resource-read time. Session state only — it
    /// changes no tool result.
    current: Arc<std::sync::Mutex<Option<String>>>,
}

impl SpinaServer {
    pub fn new() -> Self {
        SpinaServer {
            current: Arc::new(std::sync::Mutex::new(None)),
        }
    }
}

impl Default for SpinaServer {
    fn default() -> Self {
        Self::new()
    }
}

/// The skeleton a successful call makes current, if any:
/// `inspect`'s path, or the last path a `census` read cleanly.
fn current_after(name: &str, args: &Value, result: &Value) -> Option<String> {
    match name {
        "inspect" => args.get("path").and_then(Value::as_str).map(str::to_string),
        "census" => result
            .as_array()?
            .iter()
            .rev()
            .find(|row| row["ok"] == json!(true))
            .and_then(|row| row["file"].as_str())
            .map(str::to_string),
        _ => None,
    }
}

impl ServerHandler for SpinaServer {
    fn get_info(&self) -> InitializeResult {
        let mut server_info = Implementation::default();
        server_info.name = "spina".to_string();
        server_info.version = env!("CARGO_PKG_VERSION").to_string();
        let mut info = InitializeResult::default();
        info.protocol_version = ProtocolVersion::V_2026_07_28;
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .build();
        let mut extensions = ExtensionCapabilities::new();
        extensions.insert(app::UI_EXTENSION_ID.to_string(), app::extension_settings());
        capabilities.extensions = Some(extensions);
        info.capabilities = capabilities;
        info.server_info = server_info;
        info.instructions = Some(INSTRUCTIONS.to_string());
        info
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28])
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult {
            tools: tool_definitions(),
            ..Default::default()
        })
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult {
            resources: vec![app::tree_resource()],
            ..Default::default()
        })
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        // No prompts are defined; answer an empty list rather
        // than method-not-found (capability doc §6 item 5).
        Ok(ListPromptsResult::default())
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        // The one resource is a fixed URI with no template
        // variables; answer an empty list (same item as above).
        Ok(ListResourceTemplatesResult::default())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::ReadResourceResponse, ErrorData> {
        if request.uri != app::TREE_URI {
            return Err(ErrorData::invalid_params(
                format!("unknown resource: {}", request.uri),
                None,
            ));
        }
        let current = self
            .current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let outcome =
            tokio::task::spawn_blocking(move || app::render_tree(current.as_deref())).await;
        match outcome {
            Ok(html) => Ok(
                ReadResourceResult::new(vec![ResourceContents::TextResourceContents {
                    uri: app::TREE_URI.to_string(),
                    mime_type: Some(app::APP_MIME_TYPE.to_string()),
                    text: html,
                    meta: Some(app::resource_ui_meta()),
                }])
                .into(),
            ),
            Err(join) => Err(ErrorData::internal_error(
                format!("render task failed: {join}"),
                None,
            )),
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.to_string();
        if !TOOL_NAMES.contains(&name.as_str()) {
            return Err(ErrorData::invalid_params(
                format!("unknown tool: {name}"),
                None,
            ));
        }
        let arguments = Value::Object(request.arguments.unwrap_or_default());
        let current = Arc::clone(&self.current);
        let work = tokio::task::spawn_blocking(move || {
            let dispatched = dispatch(&name, &arguments);
            if let Ok(value) = &dispatched {
                if let Some(path) = current_after(&name, &arguments, value) {
                    let mut slot = current
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *slot = Some(path);
                }
            }
            render(dispatched)
        });
        match tokio::time::timeout(CALL_TIMEOUT, work).await {
            Ok(Ok(result)) => Ok(result.into()),
            Ok(Err(join)) => Err(ErrorData::internal_error(
                format!("tool task failed: {join}"),
                None,
            )),
            Err(_elapsed) => Ok(render(Err(ToolError {
                code: "SPN-TIMEOUT".to_string(),
                message: "tool exceeded its 120s timeout".to_string(),
            }))
            .into()),
        }
    }
}

/// Duplex buffer between the era guard and the SDK service.
const DUPLEX_BUFFER_BYTES: usize = 1024 * 1024;
/// Bound on the pump drain at shutdown.
const PUMP_DRAIN_SECS: u64 = 2;

async fn run_stdio() -> std::io::Result<()> {
    use rmcp::ServiceExt;
    use rmcp::transport::async_rw::AsyncRwTransport;

    let (client_side, server_side) = tokio::io::duplex(DUPLEX_BUFFER_BYTES);
    let (server_read, server_write) = tokio::io::split(server_side);
    let (client_read, client_write) = tokio::io::split(client_side);
    let stdout: guard::SharedStdout = Arc::new(Mutex::new(tokio::io::stdout()));
    let ordering = guard::Ordering::new();
    let serve = tokio::spawn(async move {
        let transport = AsyncRwTransport::new_server(server_read, server_write);
        match SpinaServer::new().serve(transport).await {
            Ok(running) => running
                .waiting()
                .await
                .map(|_| ())
                .map_err(|e| std::io::Error::other(e.to_string())),
            // Bare EOF before any lifecycle frame is a clean end.
            Err(rmcp::service::ServerInitializeError::ConnectionClosed(_)) => Ok(()),
            Err(e) => Err(std::io::Error::other(e.to_string())),
        }
    });
    let mut pump = tokio::spawn(guard::pump(
        client_read,
        Arc::clone(&stdout),
        Arc::clone(&ordering),
    ));
    let guard_result = guard::run(tokio::io::stdin(), client_write, stdout, ordering).await;
    let serve_result = match serve.await {
        Ok(result) => result,
        Err(e) => Err(std::io::Error::other(e.to_string())),
    };
    let drain = std::time::Duration::from_secs(PUMP_DRAIN_SECS);
    if tokio::time::timeout(drain, &mut pump).await.is_err() {
        pump.abort();
    }
    guard_result.and(serve_result)
}

/// Entry point for the `mcp` and `serve` verbs. With `with_a2a`,
/// the A2A HTTP face runs on its own thread alongside the stdio
/// MCP face.
pub fn run_blocking(with_a2a: bool, bind: Option<&str>) -> i32 {
    if with_a2a {
        let bind = bind.map(str::to_string);
        std::thread::spawn(move || {
            if let Err(e) = crate::a2a::serve(bind.as_deref()) {
                eprintln!("spina a2a: {e}");
            }
        });
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("spina: cannot start runtime: {e}");
            return 1;
        }
    };
    match runtime.block_on(run_stdio()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("spina: serve loop ended: {e}");
            1
        }
    }
}
