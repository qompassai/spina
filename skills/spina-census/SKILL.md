---
name: spina-census
description: Census and inspect Spine skeleton files (.skel binary or .json) with the spina MCP server — per-file read census (counts, version, sha256, animation names) and full structural inspection (bones, slots, skins, attachments, constraints, per-animation timeline census). Use when you need to know what a Spine skeleton contains, whether it parses, or how files in a corpus differ.
metadata:
  content_label: sfw
---

# Spina census and inspection

Spina reads Spine skeletons (3.6–4.3, binary `.skel` and JSON) into
the estate model. Two read-only MCP tools answer "what is in this
file":

## census

Call the `census` tool with `{"paths": ["a.skel", "b.json", ...]}`.
Each path returns one row:

- `ok: true` with `bytes`, `sha256`, `version`, `fps`, and counts:
  `bones`, `slots`, `skins`, `animations`, `ik`, `transform`,
  `slider`, `path`, `physics`, `events`, plus `animNames`.
- `ok: false` with `error` carrying the typed refusal (e.g.
  `SPN-READ-VERSION-43BINARY` for a 4.3 binary, which spina narrows
  rather than guesses). A refusal is per-file: one bad file never
  fails the batch.

Census first when triaging a corpus: it is the cheap pass that
separates parseable files from refusals before any heavier work.

## inspect

Call the `inspect` tool with `{"path": "a.skel"}` for one file at
reading grain: header (version, bounds, fps), every bone with its
parent and setup transform, slots with their bones, skins with
attachments (kind, and any embedded sequence block), constraint
names by family, event names, and a per-animation census of
timeline families (bone/slot/ik/transform/path/physics/slider/
deform/sequence, draw-order and event keys, duration).

## Notes

- The same operations exist on the CLI (`spina census <files...>`,
  and inspection is MCP/TUI-only) and as A2A tasks; results are
  identical because all faces call the same library operations.
- Counts are model counts after reading, not raw file claims: a
  file whose header lies about its contents censuses as what was
  actually decoded.
