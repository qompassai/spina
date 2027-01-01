---
name: spina-transcoder-drive
description: >-
  Drive spina, the estate's Spine-format transcoder (reader/writer
  crate of record, qompassai/spina), from its /opt install at
  0.2.0: one binary, two faces over the same ops core — the
  census/transcode/verify/oracle/selftest CLI and the 7-tool MCP
  face (census, inspect, transcode, verify, oracle, compare,
  selftest) over stdio at protocol era 2026-07-28, with A2A and
  TUI faces beside them. Covers the version-gated reader surface
  (4.2 binary primary; 4.3 binary a narrowed refusal) and the
  corpus census of record. Use when transcoding or verifying
  Spine skeleton artefacts by CLI or MCP, censusing a Spine
  corpus, inspecting one skeleton at reading grain, scoring a
  transcode against oracle exports, or checking what spina will
  and will not read. Trigger keywords: spina, spine-transcode,
  spine skeleton, SPN-READ, selftest, census 249/253, spina mcp,
  tools-list, skeleton-tree.
compatibility: Requires primo — the /opt/spina install of record (the current spina binary, not the stale spine-transcode name beside it) built from qompassai/spina; transcode, census, and verify claims are made only from that install's live surface (tools-list and card) on primo.
metadata:
  origin_lane: qompassai
  content_label: sfw
---

# Spina — Spine transcoder (install of record)

## Install of record (/opt) — refreshed 2026-12-20

- Binary: `/opt/spina/bin/spina`, version **0.2.0** (Cargo.toml,
  `server.json`, and the agent card all agree), sha256
  `7827e38d…` (live probe 2026-12-20; the 2026-12-15 build).
  Built from qompassai/spina.
- Correction to the 0.1.0 record: `/opt/spina/bin/spine-transcode`
  is **not** an identical-bytes alias any more — it is a stale
  2026-12-11 build (sha256 `fd5b366f…`) left beside the current
  binary. The install of record is `spina`; do not drive the
  stale name and call it the current surface.
- Home: `/opt/spina/` — migrated 2026-12-08 from
  `/opt/spine-transcode` (which remains as empty directory
  shells; PATH in both shells points at `/opt/spina/bin`).
- Config: none by design. The spec of record is
  `/opt/spina/specs/README.md`; the discovery pair is
  `/opt/spina/specs/server.json` + `agent-card.json` (0.2.0,
  generated from the live tools/list, sourceCommit `c72d39c`).
  `spina card` prints the card; `spina tools-list` prints the
  live tool surface as JSON — both are cheaper ground truth
  than any document, this one included.

## Faces — one binary, one ops core

Every face dispatches through the same library operations, so
results are identical across faces; pick the face the consumer
is already wired for.

- **CLI:** `spina <census|transcode|verify|oracle|selftest>`
  plus the server-face verbs `mcp|a2a|serve|tui` and the
  discovery verbs `tools-list|card`. There is no
  `--help`/`--version` flag (an unknown command is the answer).
- **MCP:** `spina mcp`, stdio, protocol era **2026-07-28 only**
  (see §MCP face for the handshake shape). 7 tools.
- **A2A:** `spina a2a` (alias `spina serve`) listens on
  `http://127.0.0.1:8731/`; tasks are message/send calls whose
  data part names an MCP tool (`{tool, arguments}`) — the same
  `mcp::dispatch` the MCP face uses.
- **TUI:** `spina tui` — interactive, needs a real terminal
  (headless it fails `SPN-TUI`). Census/verify views (`Tab`/`v`);
  the `t` key transcodes the selected file into
  `<dir>/spina-out/<stem>/`.

## CLI surface

- `spina census <file...>` — per-file read census, JSON lines.
- `spina transcode <file> <outdir>` — transcode one skeleton
  (artefact shape in §MCP tools, `transcode`).
- `spina verify <file>` — verifier-clause checks on one file.
- `spina oracle <file> <dump>` — independent-oracle bone-name
  comparison against a teardown dump.
- `spina selftest` — the positive controls. Smoke of record:
  ALL PASS (29/29 checks at the 2026-12-20 probe).

## MCP face

Invocation of record (from the agent card, so a client config
can be wired from the card alone): command
`/opt/spina/bin/spina`, args `["mcp"]`, transport stdio,
protocol era `2026-07-28`, implementation rmcp.

**Handshake (era shape, probed live 2026-12-20):** the modern
era has no classic `initialize` negotiation — a legacy
`initialize` is refused `-32022 Unsupported protocol version`
even when it names 2026-07-28. Every request instead carries
`_meta` with `io.modelcontextprotocol/protocolVersion` and
`io.modelcontextprotocol/clientCapabilities`; a request
missing them is refused `-32602` naming the missing fields.
Wire clients accordingly; do not diagnose the -32022 as a
broken install.

### The 7 tools

Annotations of record: every tool is idempotent; all but
`transcode` are read-only; `transcode` is the one destructive
(write) tool.

- **census** `{paths: [string, ...]}` (read-only) — per-file
  read census of `.skel`/`.json` skeletons: `bytes`, `sha256`,
  `version`, `fps`, and counts `bones`, `slots`, `skins`,
  `animations`, `ik`, `transform`, `slider`, `path`, `physics`,
  `events`, plus `animNames`. A file that refuses to parse
  returns its typed refusal in its own row (`ok: false`,
  `error`) instead of failing the call — one bad file never
  fails the batch. Census first when triaging a corpus: it is
  the cheap pass that separates parseable files from refusals.
  Counts are model counts after reading, not raw file claims.
- **inspect** `{path}` (read-only) — one file at reading
  grain: header (version, bounds, fps), every bone with parent
  and setup transform, slots, skins with attachment kinds and
  sequence blocks, constraint names by family, event names,
  and a per-animation timeline census. Inspection is MCP/TUI
  only — there is no CLI inspect verb. `inspect` also carries
  the MCP Apps surface: its `_meta.ui.resourceUri` is
  `ui://spina/skeleton-tree`, served as
  `text/html;profile=mcp-app` — the most recently inspected
  skeleton rendered as census counts, bone hierarchy, slots,
  skins, constraints, and timeline census. The same data is
  available as ordinary text from the tool result.
- **transcode** `{path, outdir}` (write, destructive) —
  transcode one skeleton into the estate rig format plus
  torogao-motion-clip/2 clips. Writes under `outdir`:
  `rig.json` (hierarchy, slots, skins, constraints incl.
  physics and slider carriage), `clips/<anim>.clip.json` (one
  clip per animation, baked at the skeleton's fps — 30 when
  the source omits it), `clips/<anim>.sidecar.json` (deform,
  physics, and sequence timelines that ride beside the clip),
  and `summary.json` (the same value the tool returns). The
  summary carries source `sha256`, `version`, `rigHash`,
  counts, and per-animation **losses** — typed entries (`code`
  plus detail, e.g. `PHYSICS_NOT_BAKED`, `SLIDER_NOT_BAKED`,
  `SEQUENCE_SIDECAR`) for everything the target formats
  cannot carry. Read the losses before trusting a clip: an
  empty loss list means the bake is complete; a loss is a
  named, deliberate gap, never silent. Transcode is
  deterministic — same input bytes, same `rigHash`,
  byte-identical clips (the selftest twin-run control proves
  this on every run).
- **verify** `{path}` (read-only) — verifier-clause checks
  per animation: `fkChecks`/`fkMaxErr` (at each source
  keyframe time, the evaluator's FK pose reproduces the
  setup+key value; bones under IK/transform constraints are
  counted in `fkSkippedBones`), `deformChecks`/`deformMaxErr`
  (sampled deform equals the expanded keys), and
  `bakeMaxPosErr` (decomposed local TRS recomposed under
  plain FK reproduces the evaluator's world positions — the
  shear-loss measure of the clip bake). Errors near zero are
  float-noise agreement; a large `fkMaxErr` or
  `bakeMaxPosErr` names a real reader/evaluator defect.
- **oracle** `{path, dump}` (read-only) — every parsed bone
  name must appear in the independent teardown dump text, in
  skeleton order. Returns `orderedNameMatches` and the
  `missing` names. This is the cross-implementation check:
  the dump comes from a different reader than spina's.
- **compare** `{outroot, oracle_dir}` (read-only) — the
  gate_compare surface: for each oracle export
  `oracle_dir/<name>.json` with a matching `outroot/<name>/`
  transcode, it scores physics fields at 2e-4 tolerance
  (`phys_fields_match`/`phys_fields_mismatch`/
  `phys_fields_oracle`), sequence attachment tuples
  (`seq_att_match`/`seq_att_mismatch`/`seq_att_found`),
  sidecar timeline keys (`phys_tl_keys`, `seq_tl_keys`), and
  counts `PHYSICS_NOT_BAKED` losses (`phys_not_baked`).
  (The same scorer ships as `/opt/spina/tools/gate_compare.py`.)
- **selftest** `{}` (read-only) — the verifier-clause
  positive controls: hand-authored JSON and hand-constructed
  binary fixtures (4.2, deviant 4.1, 3.8 deform, 4.3 JSON
  constructs) with known values, twin-run determinism, and
  refusal controls (a 4.3 binary and truncated files must
  refuse, with the typed codes). Returns every check's
  `{name, ok, detail}` plus `failures` and `pass`. Run it
  first: if the controls fail, no other result from the
  server is trustworthy.

## Reader surface and census of record

Spina reads Spine skeletons 3.6–4.3 (binary `.skel` and
JSON) into the estate model. 4.2 binary is the primary
surface. **4.3 binary is a narrowed refusal**
(`SPN-READ-VERSION-43BINARY` — no census specimen exists);
4.3 JSON reads (44/44 at the reader record, and the 0.2.0
selftest's 4.3-JSON controls pass live). AURA trailers stay
refused (fixed 7-byte trailer, semantics unadjudicated).

Corpus census of record: **249/253 decoded** (2026-12-08
reader-era census, carried in the repo README; no newer
corpus census has superseded it). The writer sequence (4.2
binary first) is a separate build programme; this skill
records the installed reader/transcoder surface, both faces.

## The repo skills — disposition

The primo mirror (`~/.GH/Qompass/spina/skills/`, with copies
installed at `/opt/spina/skills/`) holds three in-repo skills
— `spina-census`, `spina-transcode`, `spina-verify` —
describing the MCP face. By Owner ruling (Option B,
2026-12-20) they stay **unregistered, in-repo**; their
MCP-face content is folded into this skill, and this skill
(SK-0531) is the one registered skill of record for spina.
If the repo skills and this skill ever disagree, this skill
governs — and the disagreement is a defect to report, not a
second surface to drive.

## Census integrity

Filenames are data: enumeration is NUL-delimited only; a filename
never passes through an unquoted shell expansion; where a count is
a gate figure — the corpus census above all — it is reportable only
after two mechanically independent enumerations agree (the
fleet-census-reconcile driver or equivalent), and a surprising
count is treated as a harness defect until reconciliation proves
otherwise. (This skill's own landing supplied the evidence: an
ad-hoc shell loop word-split space-bearing filenames and reported
246/260 against a true 249/253.)

## Guardrails

- Preconditions: the live surface is read from the install of record first (spina tools-list and spina card are cheaper ground truth than any document), and the artefact under work is a Spine skeleton the census says spina reads.
- Forbidden: driving the stale spine-transcode name beside the current binary and calling it the current surface; claiming a transcode or verify result the installed binary did not produce in this session; editing the census of record to match a run instead of reporting the run against it.
- Stop conditions: the /opt binary, its specs pair, and the mirror disagree about version or surface — work stops and the disagreement is reported before any transcode claim.
- Owner-escalation: replacing or upgrading the /opt install is the Owner's act; this skill drives the install as it stands.

## Outputs

- Artefacts: transcoded or verified Spine skeleton artefacts, census results over a corpus, and oracle-score reports — each produced by the /opt install of record in the session that reports it.
- Homes: outputs land in the commissioning task's named home; the install and its specs pair live at primo /opt/spina.
- Formats: spina tools-list and spina card output are the live surface contract; skeleton artefacts are written in the target Spine format the transcode named.
- Verification: a transcode is verified by re-reading the output with spina itself, and census counts reconcile against the corpus census of record or the difference is named.
- Failure output: the artefact class spina will not read, named with the reader's own refusal — never a transcode reported from the stale binary or from another tool's read.
