# Capability doc — spina

- **Server:** spina 0.2.0 (`ai.qompass/spina`)
- **Implementation:** rmcp
- **Protocol era:** 2026-07-28
- **Transport:** stdio
- **Surface of record:**
  - The installed server at `/opt/spina/bin/spina` (invocation `spina mcp`, per `/opt/spina/specs/agent-card.json`; specs generated from source commit `c72d39c`)
  - This repo's source — with the divergence named in §6 item 2: the installed build's Apps surface lives on branch `pax/spina-apps-20261209`, not on `main`
- **Probe basis:** LIVE — `server/discover`, `tools/list`, `prompts/list`, `resources/list`, `resources/templates/list` against the installed server, 2026-12-11 (list/discover calls only; no tool calls)
- **Evidence rule:** every claim below traces to that live probe or to source in this tree — file named where it matters.
- **Scope:** this doc is descriptive and prescriptive only; it changes no code.
- **Feature-lane update (2026-12-11, branch `pax/spina-mcp-features-20261211`):** §6 items 1, 3, 4, and 5 are implemented on that branch (instructions wired, transcode annotation cured, structured outputs on 7/7 tools, empty-list hygiene); item 2's divergence no longer holds — current `main` (c4916d3) carries the Apps lineage (c72d39c). Sections below are updated in the same act; the probe basis above remains the doc's origin record.

---

## Format spec — the fixed section set for every fleet capability doc

- Every fleet MCP server carries one capability doc in its repo's docs, following this exact section set, in this order:
  - **0. Header**
    - Server name, version, registry name, implementation, protocol era, transport
    - The surface of record (installed binary / card / specs) and the date of the probe the doc rests on
    - Example:
    ```markdown
    # Capability doc — spina

    - **Server:** spina 0.2.0 (`ai.qompass/spina`)
    - **Implementation:** rmcp
    - **Protocol era:** 2026-07-28
    - **Transport:** stdio
    - **Surface of record:** the installed server at `/opt/spina/bin/spina` (probe date 2026-12-11)
    ```
  - **1. Instructions**
    - The server's `instructions` string, drafted to the surveyed pattern (see the fleet instructions survey)
    - First line ≤ 250 chars carrying the key rule (some clients show only the first 250 chars of a deferred server's first line)
    - Call rules paired with skip rules
    - Failure behaviour stated
    - Total ≤ 2,048 chars (the known client truncation ceiling)
    - The doc prints the string verbatim and its two counts
    - Example (excerpt — the string as entered, first and last lines shown):
    ```json
    "instructions": "Inspect before you transcode: census or inspect the skeleton first, and transcode only to a fresh or deliberately reused outdir — transcode overwrites rig.json, clips, and summary.json there.\n…\nRead every failure by its SPN-* code — SPN-ARG, SPN-READ-…, SPN-IO, SPN-TIMEOUT — carried as {\"error\":{\"code\",\"message\"}} in an isError result, and stop: a refusal is the reader or gate working, not an error to route around. Never invent a path, version, or bone name a tool did not return."
    ```
  - **2. Capability declarations**
    - Field by field, alphabetical (completions, experimental, extensions, logging, prompts, resources, tools)
    - Current declaration (from a live discover/probe or the code)
    - Recommended declaration
    - The behaviour that backs it — or why it stays undeclared
    - No recommended declaration without the behaviour that backs it
    - Example (one field, entered as spina enters it):
    ```json
    "resources": {}
    ```
    - Example (the field's doc entry):
    ```markdown
    - **Current:** declared `{}`
    - **Recommended:** keep `{}`
    - **Why:** `list_resources` returns exactly one resource (the skeleton tree) and `read_resource` renders it fresh at read time from the session's current skeleton; no `subscribe` and no `listChanged` (the list is static per build).
    ```
  - **3. Per-tool annotations**
    - A table over *every* tool from a live `tools/list`
    - The four hints (readOnly, destructive, idempotent, openWorld)
    - Current value (or "unset → spec default") and recommended value
    - Each justified by what the tool does in code
    - The meaning of each hint, with its spec citation
    - Example (one tool's row, and the profile it comes from):
    ```markdown
    | census | T | F | T | F | Per-file read census over caller-supplied paths; a parse refusal lands in that file's row, not as a call failure. |
    ```
    ```json
    "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
    ```
  - **4. Completions candidates**
    - Which prompt arguments / resource-template variables should complete, and from which server-held set
    - If no surface exists where completions apply, the doc says so plainly, with the evidence
    - Example (the exchange a candidate would serve):
    ```json
    → { "method": "completion/complete",
        "params": {
          "ref": { "type": "ref/prompt", "name": "recall" },
          "argument": { "name": "note", "value": "dec" } } }

    ← { "result": { "completion": {
          "values": ["decisions.md", "december-walk.md"],
          "total": 2, "hasMore": false } } }
    ```
    - Example (the no-surface verdict, as spina's doc states it):
    ```markdown
    - **Verdict: none.** Live probes return `-32601` for `prompts/list` and `resources/templates/list`, and the single resource is a fixed URI with no template variables — there is no argument surface a `completion/complete` handler could serve.
    ```
  - **5. Structured-output candidates**
    - Which tools should declare `outputSchema` and return `structuredContent` (schema shape sketched for the top candidates)
    - Which stay text, and why
    - Example (one candidate's declaration):
    ```json
    "outputSchema": { "type": "object", "properties": { "file": { "type": "string" }, "sha256": { "type": "string" }, "rigHash": { "type": "string" } }, "required": ["file", "sha256", "rigHash"] }
    ```
  - **6. Gaps summary**
    - The delta between current and recommended, ordered by value
    - The implementation backlog this doc creates
    - Example (one gap entry):
    ```markdown
    - **1. No `instructions`. — LANDED on `pax/spina-mcp-features-20261211` (see the feature-lane update in the header).**
      - The highest-leverage gap: every client session currently meets spina as a bare tool list.
      - Fix: set the §1 string in `get_info`. One string, no surface change.
    ```

---

## 1. Instructions

- **Current state: WIRED (feature branch `pax/spina-mcp-features-20261211`).**
  - `get_info` (`src/mcp.rs`) now sets `info.instructions` from the `INSTRUCTIONS` constant, which carries the §1 draft below verbatim (verified by the mcp_smoke battery: 1,457 chars, first line 191).
  - The installed `/opt` server still predates the wiring until the branch lands and `/opt` is refreshed.
- **Counts:** 1,457 chars total; first line 191 chars.
- **Cite:** [MCP schema — `instructions` on the discover/initialize result](https://modelcontextprotocol.io/specification/2026-07-28/schema)
- **What you enter:**

```json
"instructions": "Inspect before you transcode: census or inspect the skeleton first, and transcode only to a fresh or deliberately reused outdir — transcode overwrites rig.json, clips, and summary.json there.\nSpina is the clean-room Spine skeleton transcoder. It reads Spine .skel and .json skeletons (3.6-4.3) by filesystem path and emits the estate rig format plus torogao-motion-clip/2 clips; every tool is path-addressed and all arguments are required exactly as tools/list declares them.\nCall census for a cheap per-file census (a file that refuses to parse returns its typed refusal in its row), inspect for full structure, verify for verifier-clause checks, and selftest for the positive controls. Call oracle only with a teardown dump text, and compare only with a transcode outroot and a Spine-editor oracle directory.\nThe Apps skeleton tree renders the session's most recently inspected skeleton — or the last file census read cleanly; inspect updates it, transcode, verify, oracle, compare, and selftest do not. Read the tree as a view only; the same data is in inspect and census text.\nIf the question is not about a Spine skeleton file on disk, do not call spina at all.\nRead every failure by its SPN-* code — SPN-ARG, SPN-READ-…, SPN-IO, SPN-TIMEOUT — carried as {\"error\":{\"code\",\"message\"}} in an isError result, and stop: a refusal is the reader or gate working, not an error to route around. Never invent a path, version, or bone name a tool did not return."
```

- **Drafting notes** — each rule forced by the live surface or the source:
  - The overwrite warning is literal: `transcode_file` (`src/ops.rs`) writes with `fs::write` to fixed names under `outdir` (see §3).
  - The session-state rule is `current_after` in `src/mcp.rs`: only a successful `inspect` (its `path`) or `census` (the last row with `ok == true`, by its `file`) sets the session's current skeleton; no other tool touches it, and it changes no tool result.
  - The failure shape is `render` + `ToolError::to_payload` in `src/mcp.rs`: domain failures are `isError` text results carrying `{"error":{"code","message"}}`; an unknown tool is instead a protocol error (`-32602`); a call exceeding the 120 s bound returns code `SPN-TIMEOUT`.

## 2. Capability declarations

- **Source:** the live `server/discover` result (installed server, 2026-12-11).
- **Current declarations, as returned:**

```json
"capabilities": {
  "extensions": { "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] } },
  "resources": {},
  "tools": {}
}
```

- **Net:**
  - The declared set is honest for the installed build.
  - The capability-class gaps are the missing `instructions` (§1) and the fact that this declaration set is not reproducible from `main` (§6 item 2).

### completions

- **Current:** undeclared
- **Recommended:** stay undeclared
- **Why:**
  - No surface exists for completions to attach to: live `prompts/list` and `resources/templates/list` both answer `-32601` (see §4).
  - Declaring it would promise a handler with nothing to complete.
- **Cite:** [MCP — Completion](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/completion)
- **What you enter** (only if a surface existed — spina enters nothing):

```json
"completions": {}
```

### experimental

- **Current:** undeclared
- **Recommended:** stay undeclared
- **Why:**
  - The server offers no experimental, non-standard capability.
  - Everything it does is in the era's core surface or the one declared extension.
- **Cite:** [MCP schema — `experimental` capability map](https://modelcontextprotocol.io/specification/2026-07-28/schema)
- **What you enter** (spina enters nothing):

```json
"experimental": {}
```

### extensions

- **Current:** `io.modelcontextprotocol/ui` with `mimeTypes: ["text/html;profile=mcp-app"]`
- **Recommended:** keep, unchanged
- **Why:**
  - Backed in code: `get_info` (`src/mcp.rs`) inserts `app::UI_EXTENSION_ID` with `app::extension_settings()` (`src/app.rs`).
  - `inspect`'s tool definition carries the `_meta.ui.resourceUri` link to `ui://spina/skeleton-tree` — verified live in `tools/list`.
  - Verified live: the resource is in `resources/list` with an empty-domain CSP and no requested permissions.
- **Cite:** [MCP — Extensions overview](https://modelcontextprotocol.io/extensions/overview)
- **What you enter:**

```json
"extensions": { "io.modelcontextprotocol/ui": { "mimeTypes": ["text/html;profile=mcp-app"] } }
```

### logging

- **Current:** undeclared
- **Recommended:** stay undeclared
- **Why:**
  - The server emits no `notifications/message`; its diagnostics go to stderr (e.g. the A2A and serve-loop lines in `src/mcp.rs`).
  - Logging is also deprecated in the 2026-07-28 era.
  - Nothing to declare.
- **Cite:** [MCP — Logging](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/logging)
- **What you enter** (spina enters nothing):

```json
"logging": {}
```

### prompts

- **Current:** undeclared
- **Recommended:** stay undeclared
- **Why:**
  - The server defines no prompts; since the feature lane, `prompts/list` answers an empty list rather than `-32601` (see §6 item 5). The capability stays undeclared — the empty list is hygiene, not a prompts surface.
  - Its guidance to callers belongs in `instructions` (§1), not in prompt templates it does not have.
- **Cite:** [MCP — Prompts](https://modelcontextprotocol.io/specification/2026-07-28/server/prompts)
- **What you enter** (spina enters nothing):

```json
"prompts": { "listChanged": false }
```

### resources

- **Current:** declared `{}`
- **Recommended:** keep `{}`
- **Why:**
  - Backed: `list_resources` returns exactly one resource, `ui://spina/skeleton-tree` (`app::tree_resource`, `src/app.rs`), and `read_resource` renders it fresh at read time — a new `inspect` + `census` of the session's current skeleton (`app::render_tree`).
  - The session shape, exactly: the current skeleton is the path of the most recent successful `inspect`, or the last path a `census` read cleanly; before any such call the resource renders an explicit empty state (`{"path": null}` payload), and a skeleton that no longer parses carries its typed refusal in the payload instead of failing the read. Any other URI is a typed refusal (`invalid_params`, "unknown resource").
  - No `subscribe` — no resource-update notifications exist; a client must re-read after an `inspect` to see the new tree.
  - No `listChanged` — the list is one static entry per build; both flags correctly absent.
- **Cite:** [MCP — Resources](https://modelcontextprotocol.io/specification/2026-07-28/server/resources)
- **What you enter:**

```json
"resources": {}
```

### tools

- **Current:** declared `{}`
- **Recommended:** keep `{}`
- **Why:**
  - Backed: 7 tools served from compiled-in definitions (`tool_specs()` / `tool_definitions()`, `src/mcp.rs`); the same `dispatch` backs the A2A face.
  - No `listChanged` — the tool list cannot change within a build, so the flag's absence is accurate.
  - All tools are path-addressed: every argument names a filesystem path (or, for `oracle`, a path plus caller-supplied dump text); the server holds no catalogue, registry, or configuration the tools read from.
- **Cite:** [MCP — Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)
- **What you enter:**

```json
"tools": {}
```

## 3. Per-tool annotations

- **Source:** live `tools/list` against the installed server — **7 tools**, and every one carries all four hints explicitly; spina sets annotations from birth.
- **In source:** `tool_specs()` in `src/mcp.rs` carries a `(readOnly, destructive, idempotent)` triple per tool, and `tool_definitions()` builds `ToolAnnotations::from_raw(None, …, Some(false))` — `openWorldHint` is hard-coded false for every tool:
  - `READ` = readOnly T / destructive F / idempotent T, used by six tools
  - `transcode` = F / F / T
- **Defaults:** "spec default" never applies, because nothing is unset.
- **Cite:** [MCP — Tools (annotations)](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)
- **What you enter — the read profile:**

```json
"annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
```

- **What you enter — the transcode profile (pre-cure, as probed):**

```json
"annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
```

- **What you enter — the transcode profile (cured on the feature branch, the §6 item-3 fix):**

```json
"annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false }
```

- **What each hint means** (spec wording, [MCP schema — `ToolAnnotations`](https://modelcontextprotocol.io/specification/2026-07-28/schema)):
  - **`readOnlyHint`** — if true, the tool does not modify its environment.
    - Default when omitted: **false**.
    - Cite: [MCP schema — `ToolAnnotations`](https://modelcontextprotocol.io/specification/2026-07-28/schema)
  - **`destructiveHint`** — if true, the tool may perform destructive updates to its environment; if false, the tool performs only additive updates.
    - Meaningful only when `readOnlyHint` is false.
    - Default when omitted: **true**.
    - Cite: [MCP schema — `ToolAnnotations`](https://modelcontextprotocol.io/specification/2026-07-28/schema)
  - **`idempotentHint`** — if true, calling the tool repeatedly with the same arguments will have no additional effect on its environment.
    - Meaningful only when `readOnlyHint` is false.
    - Default when omitted: **false**.
    - Cite: [MCP schema — `ToolAnnotations`](https://modelcontextprotocol.io/specification/2026-07-28/schema)
  - **`openWorldHint`** — if true, the tool may interact with an "open world" of external entities; if false, the tool's domain of interaction is closed.
    - The schema's own example: the world of a web search tool is open, whereas that of a memory tool is not.
    - Default when omitted: **true**.
    - Cite: [MCP schema — `ToolAnnotations`](https://modelcontextprotocol.io/specification/2026-07-28/schema)
  - **Standing caveat (the schema's own note):** all annotation properties are *hints* — they are not guaranteed to faithfully describe tool behaviour, and clients should never make tool-use decisions based on annotations received from untrusted servers.
    - Cite: [MCP — Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)

### Reads

- **Verdict:** the current profile is correct for all six; no change recommended.
- **Why:** each is a pure read over caller-supplied files (or, for `selftest`, over fixtures the server constructs in memory), with no writes — so readOnly T, destructive F, idempotent T, openWorld F is exact.
- **One precision:** `inspect` and `census` do update the server's in-session current-skeleton slot on success (`current_after`, `src/mcp.rs`), but that slot changes no tool result and no file — it only selects what the Apps resource renders — so readOnly T stands.

| Tool | readOnly | destructive | idempotent | openWorld | Justification (from the tool definitions and dispatch) |
|---|---|---|---|---|---|
| census | T | F | T | F | Per-file read census over caller-supplied paths; a parse refusal lands in that file's row instead of failing the call. |
| inspect | T | F | T | F | Detailed structural inspection of one skeleton file; also the Apps-linked tool (`_meta.ui`), which is not an annotation concern. Sets the session's current skeleton on success (see the precision above). |
| verify | T | F | T | F | Verifier-clause checks (FK, deform, bake) on one file, reported per animation; writes nothing. |
| oracle | T | F | T | F | Compares parsed bone names against caller-supplied teardown dump text, in skeleton order; reads only the named file. |
| compare | T | F | T | F | Scores an existing transcode output tree against an oracle directory of editor exports; reads both trees, writes neither. |
| selftest | T | F | T | F | Runs the verifier-clause positive controls over hand-authored fixtures with known values; takes no arguments, touches no caller files. |

### Writes

- **Verdict:** there is exactly one write, and its `destructiveHint` is the section's real finding — see the bolded row.

| Tool | readOnly | destructive | idempotent | openWorld | Justification |
|---|---|---|---|---|---|
| transcode | F | **F → T (cured)** | T | F | Writes `rig.json`, `clips/<anim>.clip.json` + `.sidecar.json`, and `summary.json` under `outdir` (`transcode_file`, `src/ops.rs`). Idempotent T is correct: the same input converges to the same output tree (the pipeline's twin-run determinism is a selftest control). But the writes are `fs::write` to fixed names — re-running into an existing `outdir`, or pointing `outdir` at a tree holding anything else under those names, **overwrites** it, and overwriting data is the spec's own example of a destructive update, not an additive one. destructiveHint F understates the one tool a client most needs warning about. |

- **openWorld F is correct for all 7:** spina interacts only with filesystem paths the caller names, never with an external or open set of entities.

## 4. Completions candidates

- **Verdict: none — plainly, with the evidence.**
- **Why:**
  - Completions attach to prompt arguments and resource-template variables.
  - Live probes of the installed server return `-32601` for both `prompts/list` and `resources/templates/list`.
  - The single resource is a fixed URI (`ui://spina/skeleton-tree`) with no template variables.
  - There is no argument surface a `completion/complete` handler could serve, so the `completions` capability stays undeclared (§2).
- **The near-miss worth recording:**
  - Every tool argument is a filesystem path (`path`, `paths`, `outdir`, `outroot`, `oracle_dir`), which *looks* like a completions candidate.
  - But completions do not apply to tool arguments — only to prompt arguments and resource-template variables — and the server holds no path catalogue to complete from; the paths are the caller's own filesystem.
  - If spina ever grows prompts (e.g. a "transcode this skeleton" prompt taking a path argument), that argument becomes the first real candidate.
  - Until then: nothing to build.
- **Cite:** [MCP — Completion](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/completion)
- **What you enter** (the exchange shape, for when a surface exists — spina serves none today):

```json
→ { "method": "completion/complete",
    "params": {
      "ref": { "type": "ref/prompt", "name": "recall" },
      "argument": { "name": "note", "value": "dec" } } }

← { "result": { "completion": {
      "values": ["decisions.md", "december-walk.md"],
      "total": 2, "hasMore": false } } }
```

## 5. Structured-output candidates

- **The finding (as probed; cured on the feature branch):**
  - At probe time no tool declared an `outputSchema` and no tool returned `structuredContent`.
  - As of `pax/spina-mcp-features-20261211`, all 7 tools declare `outputSchema` pinned from their actual `ops` return values (note two pins differ from the §5 sketches below: census's `animations` is an integer count with names in `animNames`, and its schema's top level is the array itself), and `render` returns success via `CallToolResult::structured`, so the text block is byte-unchanged and the same Value rides as `structuredContent`. Failures stay text-only `isError` results, as recommended below.
  - Every handler already returns a structured `serde_json::Value` from the shared `dispatch` (`src/mcp.rs`).
- **In source:** `render` in `src/mcp.rs` serialises that value into a single text block (`value.to_string()`) on success — the structure exists and is flattened at the wrapper.
  - Failures stay `isError` results carrying the typed `{"error":{"code","message"}}` payload as text — by design, and correctly so.
- **Recommendation:** return `structuredContent` alongside the text and declare `outputSchema` for the candidates below — clients currently have to re-parse text to consume counts, hashes, and per-animation results that were structured one function earlier.
- **Cite:** [MCP — Tools (`outputSchema` / `structuredContent`)](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)

- **Candidate 1 — inspect** (the structural surface every caller and the Apps tree build on)
  - Field set sketched from the tool description; to be pinned from `ops::inspect_file`'s return value at implementation time.
  - **What you enter:**

```json
"outputSchema": { "type": "object", "properties": { "header": { "type": "object", "properties": { "version": { "type": "string" }, "fps": { "type": "number" } } }, "bones": { "type": "array", "items": { "type": "object", "properties": { "name": { "type": "string" } } } }, "slots": { "type": "array" }, "skins": { "type": "array" }, "animations": { "type": "array" } } }
```

- **Candidate 2 — census** (the batch entry point; its result is already an array of per-file rows)
  - Row shape per the tool description, including the typed-refusal row form.
  - **What you enter:**

```json
"outputSchema": { "type": "array", "items": { "type": "object", "properties": { "file": { "type": "string" }, "ok": { "type": "boolean" }, "sha256": { "type": "string" }, "version": { "type": "string" }, "bones": { "type": "integer" }, "slots": { "type": "integer" }, "skins": { "type": "integer" }, "animations": { "type": "array", "items": { "type": "string" } } } } }
```

- **Candidate 3 — transcode** (the summary is the receipt: rig hash, per-animation channels and typed losses)
  - Shape taken from the `summary` object `transcode_file` builds and returns (`src/ops.rs`).
  - **What you enter:**

```json
"outputSchema": { "type": "object", "properties": { "file": { "type": "string" }, "sha256": { "type": "string" }, "version": { "type": "string" }, "rigHash": { "type": "string" }, "bones": { "type": "integer" }, "slots": { "type": "integer" }, "animations": { "type": "array", "items": { "type": "object", "properties": { "animation": { "type": "string" }, "channels": { "type": "integer" }, "losses": { "type": "array" } } } } }, "required": ["file", "sha256", "rigHash"] }
```

- **Candidate 4 — selftest** (the pass/fail envelope is small, stable, and already exactly this shape in `dispatch`)
  - **What you enter:**

```json
"outputSchema": { "type": "object", "properties": { "checks": { "type": "array", "items": { "type": "object", "properties": { "name": { "type": "string" }, "ok": { "type": "boolean" }, "detail": { "type": "string" } } } }, "failures": { "type": "integer" }, "pass": { "type": "boolean" } }, "required": ["checks", "failures", "pass"] }
```

- **Candidate 5 — verify / compare / oracle** (per-animation check counts, scores, and missing-name lists)
  - Follow the same pattern at lower urgency — declare once each shape is pinned from its `ops` return value.
- **What stays text: error results, deliberately.**
  - A refusal is a sentence with a name (`SPN-ARG`, `SPN-READ-…`, `SPN-IO`, `SPN-TIMEOUT`).
  - Forcing it into a schema would spend the schema budget where no client needs machine shape.
  - The `isError` flag already carries the machine-readable part.

## 6. Gaps summary — the backlog this doc creates, ordered by value

- **1. No `instructions`.**
  - The highest-leverage gap: every client session currently meets spina as a bare tool list.
  - The non-obvious rules (inspect-before-transcode, the overwrite semantics of `outdir`, which calls move the Apps tree's current skeleton, the SPN-* refusal semantics) are exactly what the field exists to carry.
  - Fix: set the §1 string in `get_info`. One string, no surface change.
- **2. DIVERGENCE — the installed surface is not reproducible from `main`. — RESOLVED on current main (c4916d3 carries the Apps lineage c72d39c; verified firsthand by the feature lane). The text below is the historical finding against f5fcf53.**
  - The installed 0.2.0 build (specs sourceCommit `c72d39c`) carries the Apps surface — `src/app.rs`, the extensions declaration, resources, the `inspect` `_meta.ui` link, and the session current-skeleton state — which exists only on `pax/spina-apps-20261209`; `main` (`f5fcf53`) is that branch's ancestor and its `src/mcp.rs` enables tools only.
  - A rebuild from `main` silently drops the extensions declaration, the skeleton-tree resource, and the `_meta.ui` link while the `/opt` card and specs keep advertising them.
  - Fix: land the apps lineage on `main` (an Owner act, outside this doc), or restamp the card to name its true source branch.
- **3. `transcode` is annotated non-destructive but overwrites. — CURED on `pax/spina-mcp-features-20261211` (destructiveHint now true).**
  - It is the server's only write, and it `fs::write`s fixed filenames under `outdir`, replacing whatever a previous run — or anything else — left under those names.
  - A client trusting destructiveHint F cannot tell it apart from an additive write.
  - Fix: the one-triple change in §3 (destructive F → T; idempotent T stands).
- **4. `outputSchema` declared on 0 of 7 tools and no `structuredContent` returned, though every handler returns a structured `Value`. — LANDED on `pax/spina-mcp-features-20261211`: 7 of 7 declared, `structuredContent` on every success.**
  - The payload discipline exists; the wrapper flattens it to text.
  - Fix: emit `structuredContent` in `render` and declare the pinned shapes, inspect / census / transcode / selftest first (§5).
  - Pure declaration-and-emission work against an existing behaviour.
- **5. `prompts/list` and `resources/templates/list` answer `-32601` instead of empty lists. — LANDED on `pax/spina-mcp-features-20261211`: the era guard forwards both methods and the handler answers empty lists (rmcp's defaults, made explicit); genuinely unknown methods still answer `-32601`.**
  - Both capabilities are honestly undeclared, so method-not-found is defensible — but sibling fleet servers return empty lists, and a client probing generically reads `-32601` as a broken server rather than an absent surface.
  - Fix: answer both with empty lists, or record the refusal as deliberate. Lowest value; a consistency item, not a correctness one.
- **Everything else probed needs no work:**
  - The capability declarations for the installed build
  - The remaining six tools' annotations
  - The absence of completions and prompts
