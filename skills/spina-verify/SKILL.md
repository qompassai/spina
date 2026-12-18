---
name: spina-verify
description: Verify Spine skeleton reads with the spina MCP server — per-animation FK/deform/bake agreement checks (verify), independent-oracle bone-name comparison (oracle), gate_compare scoring of a transcode tree against Spine-editor exports (compare), and the selftest positive controls. Use when a skeleton, a reader change, or a transcode must be proven rather than assumed.
metadata:
  content_label: sfw
---

# Spina verification

Four read-only MCP tools, in the order a verification usually runs:

## selftest

Call `selftest` with `{}`. It runs the verifier-clause positive
controls — hand-authored JSON and hand-constructed binary fixtures
(4.2, deviant 4.1, 3.8 deform, 4.3 JSON constructs) with known
values, twin-run determinism, and refusal controls (a 4.3 binary
and truncated files must refuse, with the typed codes). Returns
every check's `{name, ok, detail}` plus `failures` and `pass`.
Run it first: if the controls fail, no other result from the
server is trustworthy.

## verify

Call `verify` with `{"path": "a.skel"}`. Per animation it reports:

- `fkChecks` / `fkMaxErr` — at each source keyframe time, the
  evaluator's FK pose reproduces the setup+key value (bones under
  IK/transform constraints are counted in `fkSkippedBones`).
- `deformChecks` / `deformMaxErr` — sampled deform at keyframe
  times equals the expanded keys.
- `bakeMaxPosErr` — decomposed local TRS recomposed under plain
  FK reproduces the evaluator's world positions (the shear-loss
  measure of the clip bake).

Errors near zero (float noise) are agreement; a large `fkMaxErr`
or `bakeMaxPosErr` names a real reader/evaluator defect.

## oracle

Call `oracle` with `{"path": "a.skel", "dump": "teardown.txt"}`:
every parsed bone name must appear in the independent teardown
dump, in skeleton order. Returns `orderedNameMatches` and the
`missing` names. This is the cross-implementation check — the
dump comes from a different reader than spina's.

## compare

Call `compare` with `{"outroot": "out", "oracle_dir": "oracle"}` —
the gate_compare surface. For each oracle export
`oracle/<name>.json` with a matching `out/<name>/` transcode, it
scores physics fields at 2e-4 tolerance (`phys_fields_match` /
`phys_fields_mismatch` / `phys_fields_oracle`), sequence
attachment tuples (`seq_att_match` / `seq_att_mismatch` /
`seq_att_found`), sidecar timeline keys (`phys_tl_keys`,
`seq_tl_keys`), and counts `PHYSICS_NOT_BAKED` losses
(`phys_not_baked`).

## Notes

- CLI equivalents: `spina selftest`, `spina verify <file>`,
  `spina oracle <file> <dump>`.
- All four are also A2A tasks and TUI views (`Tab`/`v` in the
  TUI); every face runs the same library operations.
