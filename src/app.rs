//! The MCP Apps surface (SEP-1865, `io.modelcontextprotocol/ui`).
//!
//! One read-only App: the skeleton tree. The server advertises
//! the Apps extension in its capabilities, declares the tree as
//! an ordinary `ui://` resource carrying the Apps MIME type, and
//! links it from `inspect` via the tool's `_meta.ui.resourceUri`.
//! The HTML is a single self-contained file (no external origins
//! — the resource's `_meta.ui.csp` allows none) rendered at read
//! time from a fresh `inspect` + `census` of the skeleton this
//! session most recently inspected or censused; when a host's
//! bridge answers, the page can refresh itself by calling
//! `inspect` / `census` through the host.
//!
//! The render bound: a resource read re-reads exactly one file —
//! the current skeleton — from disk. It never scans directories
//! and never touches any other skeleton.
//!
//! Graceful degradation is structural, not a fallback path:
//! `inspect` and `census` keep returning their complete results
//! as ordinary text whether or not the client declared the
//! extension. The App is an enhancement for hosts that render
//! it, never the only path to the data.

use rmcp::model::{MetaObject, Resource};
use serde_json::{json, Map, Value};

use crate::ops;

/// The Apps extension identifier (SEP-1865).
pub const UI_EXTENSION_ID: &str = "io.modelcontextprotocol/ui";

/// The one Apps resource this server serves.
pub const TREE_URI: &str = "ui://spina/skeleton-tree";

/// The Apps profile MIME type the tree is served as.
pub const APP_MIME_TYPE: &str = "text/html;profile=mcp-app";

/// The settings object advertised for the extension: the MIME
/// types this server can serve as Apps.
pub fn extension_settings() -> Map<String, Value> {
    let mut settings = Map::new();
    settings.insert(
        "mimeTypes".to_string(),
        json!(["text/html;profile=mcp-app"]),
    );
    settings
}

/// The resource-level `_meta` for the tree: the Apps `ui` object.
/// The page is fully self-contained, so the CSP allows no
/// external origins of any kind and no host permissions are
/// requested.
pub fn resource_ui_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert(
        "ui".to_string(),
        json!({
            "csp": {
                "connectDomains": [],
                "resourceDomains": [],
                "frameDomains": [],
                "baseUriDomains": [],
            },
            "permissions": {},
        }),
    );
    meta
}

/// The tool-level `_meta` linking a tool to its App resource.
pub fn tool_ui_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert("ui".to_string(), json!({"resourceUri": TREE_URI}));
    meta
}

/// The skeleton tree as a listable resource.
pub fn tree_resource() -> Resource {
    let mut resource = Resource::new(TREE_URI, "skeleton-tree");
    resource.title = Some("Skeleton tree".to_string());
    resource.description = Some(
        "The Spine skeleton this session most recently inspected, rendered as an \
         MCP App: census counts, the bone hierarchy, slots, skins, constraints, \
         and a per-animation timeline census. The same data is available as \
         ordinary text from the inspect and census tools."
            .to_string(),
    );
    resource.mime_type = Some(APP_MIME_TYPE.to_string());
    resource.meta = Some(resource_ui_meta());
    resource
}

/// Render the tree HTML from a fresh `inspect` + `census` of the
/// session's current skeleton, taken at read time. With no
/// current skeleton (nothing inspected yet this session) the
/// payload is the explicit empty state; a skeleton that no
/// longer parses carries its typed refusal in the payload
/// instead of failing the read.
pub fn render_tree(current: Option<&str>) -> String {
    let payload = match current {
        Some(path) => {
            let census = ops::census_one(path);
            match ops::inspect_file(path) {
                Ok(inspect) => json!({
                    "path": path,
                    "census": census,
                    "inspect": inspect,
                }),
                Err(e) => json!({
                    "path": path,
                    "census": census,
                    "error": e,
                }),
            }
        }
        None => json!({"path": Value::Null}),
    };
    embed_payload(&payload)
}

/// Embed a JSON payload in the page. The payload rides in an
/// `application/json` script block; `<` is escaped so a bone,
/// slot, or animation name can never close the block early.
fn embed_payload(payload: &Value) -> String {
    let raw = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let safe = raw.replace('<', "\\u003c");
    PAGE.replace("__SKELETON_PAYLOAD__", &safe)
}

const PAGE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Spina — skeleton tree</title>
<style>
  body { font-family: system-ui, sans-serif; margin: 1rem; color: #1a1a1a; }
  h1 { font-size: 1.15rem; margin: 0 0 .25rem; }
  h2 { font-size: 1rem; margin: 1.1rem 0 .4rem; }
  .sub { color: #555; font-size: .85rem; margin-bottom: .75rem; }
  .chips { display: flex; flex-wrap: wrap; gap: .4rem; margin-bottom: .9rem; }
  .chip { border: 1px solid #bbb; border-radius: 999px; padding: .15rem .6rem; font-size: .8rem; }
  ul.tree { list-style: none; padding-left: 1.1rem; font-size: .85rem; }
  ul.tree > li { margin: .15rem 0; }
  .bone { font-weight: 600; }
  .meta { color: #666; font-size: .78rem; }
  table { border-collapse: collapse; width: 100%; font-size: .85rem; }
  th, td { border-bottom: 1px solid #ddd; text-align: left; padding: .3rem .45rem; vertical-align: top; }
  .empty, .error { font-size: .85rem; }
  .error { color: #b3261e; }
</style>
</head>
<body>
<h1>Skeleton tree</h1>
<div class="sub" id="sub">Loading skeleton…</div>
<div class="chips" id="chips"></div>
<div id="tree"></div>
<script type="application/json" id="skeleton-data">__SKELETON_PAYLOAD__</script>
<script>
"use strict";
function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
    return {"&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"}[c];
  });
}
function chip(label, value) {
  var span = document.createElement("span");
  span.className = "chip";
  span.textContent = label + ": " + value;
  return span;
}
function render(payload) {
  var sub = document.getElementById("sub");
  var chips = document.getElementById("chips");
  var box = document.getElementById("tree");
  chips.innerHTML = "";
  box.innerHTML = "";
  if (!payload || !payload.path) {
    sub.textContent = "No skeleton inspected yet this session.";
    var p = document.createElement("p");
    p.className = "empty";
    p.textContent = "Call the inspect tool on a Spine skeleton file; its tree renders here.";
    box.appendChild(p);
    return;
  }
  sub.textContent = payload.path;
  var census = payload.census || {};
  if (census.ok) {
    [["bones", census.bones], ["slots", census.slots], ["skins", census.skins],
     ["animations", census.animations], ["ik", census.ik], ["transform", census.transform],
     ["path", census.path], ["physics", census.physics], ["slider", census.slider],
     ["events", census.events], ["version", census.version], ["fps", census.fps]
    ].forEach(function (pair) {
      if (pair[1] != null) chips.appendChild(chip(pair[0], pair[1]));
    });
  }
  if (payload.error) {
    var err = document.createElement("p");
    err.className = "error";
    err.textContent = payload.error;
    box.appendChild(err);
    return;
  }
  var insp = payload.inspect || {};
  var bones = insp.bones || [];
  var byParent = {};
  bones.forEach(function (b) {
    var key = b.parent == null ? "" : b.parent;
    (byParent[key] = byParent[key] || []).push(b);
  });
  function boneList(parentKey) {
    var ul = document.createElement("ul");
    ul.className = "tree";
    (byParent[parentKey] || []).forEach(function (b) {
      var li = document.createElement("li");
      li.innerHTML = '<span class="bone">' + esc(b.name) + "</span>" +
        ' <span class="meta">x ' + esc(b.x) + ", y " + esc(b.y) +
        ", rot " + esc(b.rotation) + ", len " + esc(b.length) + "</span>";
      var kids = byParent[b.name] || [];
      if (kids.length) li.appendChild(boneList(b.name));
      ul.appendChild(li);
    });
    return ul;
  }
  var h = document.createElement("h2");
  h.textContent = "Bones";
  box.appendChild(h);
  box.appendChild(boneList(""));
  var slots = insp.slots || [];
  if (slots.length) {
    var hs = document.createElement("h2");
    hs.textContent = "Slots";
    box.appendChild(hs);
    var table = document.createElement("table");
    table.innerHTML = "<thead><tr><th>Slot</th><th>Bone</th><th>Attachment</th></tr></thead>";
    var tbody = document.createElement("tbody");
    slots.forEach(function (s) {
      var tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(s.name) + "</td><td>" + esc(s.bone) +
        "</td><td>" + esc(s.attachment == null ? "" : s.attachment) + "</td>";
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    box.appendChild(table);
  }
  var anims = insp.animations || [];
  if (anims.length) {
    var ha = document.createElement("h2");
    ha.textContent = "Animations";
    box.appendChild(ha);
    var atable = document.createElement("table");
    atable.innerHTML = "<thead><tr><th>Animation</th><th>Duration</th><th>Bone timelines</th><th>Slot timelines</th><th>Event keys</th></tr></thead>";
    var abody = document.createElement("tbody");
    anims.forEach(function (a) {
      var tr = document.createElement("tr");
      tr.innerHTML = "<td>" + esc(a.name) + "</td><td>" + esc(a.duration) +
        "</td><td>" + esc(a.boneTimelines) + "</td><td>" + esc(a.slotTimelines) +
        "</td><td>" + esc(a.eventKeys) + "</td>";
      abody.appendChild(tr);
    });
    atable.appendChild(abody);
    box.appendChild(atable);
  }
}
var initial = JSON.parse(document.getElementById("skeleton-data").textContent);
render(initial);
// MCP Apps bridge (SEP-1865): when a host renders this page, it
// answers ui/initialize over postMessage; the app may then ask
// the host to call inspect / census for the embedded path and
// push fresh results back. If no host answers, the embedded
// snapshot above stands — degradation is the default.
(function () {
  if (window.parent === window) return;
  if (!initial.path) return;
  var nextId = 1;
  var pending = {};
  window.addEventListener("message", function (ev) {
    var msg = ev.data;
    if (!msg || msg.jsonrpc !== "2.0") return;
    if (msg.id != null && pending[msg.id]) {
      var done = pending[msg.id];
      delete pending[msg.id];
      done(msg.result);
    } else if (msg.method === "ui/notifications/tool-result") {
      var content = (msg.params && msg.params.content) || [];
      for (var i = 0; i < content.length; i++) {
        if (content[i].type === "text") {
          try {
            var value = JSON.parse(content[i].text);
            if (value && value.bones) {
              initial.inspect = value;
              render(initial);
            }
          } catch (e) { /* keep the embedded snapshot */ }
        }
      }
    }
  });
  function send(method, params) {
    return new Promise(function (resolve) {
      var id = nextId++;
      pending[id] = resolve;
      window.parent.postMessage({jsonrpc: "2.0", id: id, method: method, params: params}, "*");
    });
  }
  function textOf(result) {
    var content = (result && result.content) || [];
    for (var i = 0; i < content.length; i++) {
      if (content[i].type === "text") return content[i].text;
    }
    return null;
  }
  send("ui/initialize", {
    protocolVersion: "2026-01-26",
    appInfo: {name: "spina-skeleton-tree", version: "1"},
    appCapabilities: {}
  }).then(function () {
    return send("tools/call", {name: "inspect", arguments: {path: initial.path}});
  }).then(function (result) {
    var text = textOf(result);
    if (text) {
      try { initial.inspect = JSON.parse(text); } catch (e) { /* keep snapshot */ }
    }
    return send("tools/call", {name: "census", arguments: {paths: [initial.path]}});
  }).then(function (result) {
    var text = textOf(result);
    if (text) {
      try {
        var rows = JSON.parse(text);
        if (rows && rows.length) initial.census = rows[0];
      } catch (e) { /* keep snapshot */ }
    }
    render(initial);
  }).catch(function () { /* embedded snapshot stands */ });
})();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_cannot_close_the_script_block() {
        let payload = json!({"x": "</script><script>alert(1)</script>"});
        let page = embed_payload(&payload);
        // The only literal closing script tags are the template's own two.
        assert_eq!(page.matches("</script>").count(), 2);
        assert!(page.contains("\\u003c/script>"));
    }

    #[test]
    fn tree_resource_carries_the_apps_shape() {
        let resource = tree_resource();
        assert_eq!(resource.uri, TREE_URI);
        assert_eq!(resource.mime_type.as_deref(), Some(APP_MIME_TYPE));
        let meta = resource.meta.expect("resource _meta");
        let ui = meta.get("ui").expect("ui object");
        assert_eq!(ui["csp"]["connectDomains"], json!([]));
        assert_eq!(ui["csp"]["resourceDomains"], json!([]));
        assert_eq!(ui["csp"]["frameDomains"], json!([]));
        assert_eq!(ui["csp"]["baseUriDomains"], json!([]));
        assert_eq!(ui["permissions"], json!({}));
    }

    #[test]
    fn extension_settings_name_the_apps_mime_type() {
        let settings = extension_settings();
        assert_eq!(settings["mimeTypes"], json!([APP_MIME_TYPE]));
    }

    #[test]
    fn empty_state_renders_without_a_skeleton() {
        let page = render_tree(None);
        assert!(page.contains("id=\"skeleton-data\""));
        assert!(page.contains("\"path\":null"));
    }
}
