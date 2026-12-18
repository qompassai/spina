---
name: spina-transcode
description: Transcode a Spine skeleton file (.skel binary or .json, versions 3.6–4.3) into the estate rig format plus torogao-motion-clip/2 clips with the spina MCP server's transcode tool. Use when a Spine animation must become estate rig/clip artefacts, or when checking what a transcode loses (typed losses per animation).
metadata:
  content_label: sfw
---

# Spina transcode

Call the `transcode` tool with
`{"path": "in.skel", "outdir": "out/name"}`. It writes, under
`outdir`:

- `rig.json` — the estate rig: hierarchy, slots, skins, constraints
  (including physics and slider carriage).
- `clips/<anim>.clip.json` — one torogao-motion-clip/2 clip per
  animation, baked at the skeleton's fps (30 when the source omits
  it).
- `clips/<anim>.sidecar.json` — the sidecar: deform, physics, and
  sequence timelines that ride beside the clip rather than in it.
- `summary.json` — the same value the tool returns.

The return value is the summary: source `sha256`, `version`,
`rigHash`, bone/slot counts, and per animation the channel count
and its **losses** — typed entries (`code` plus detail) for
everything the target formats cannot carry (e.g.
`PHYSICS_NOT_BAKED`, `SLIDER_NOT_BAKED`, `SEQUENCE_SIDECAR`). Read
the losses before trusting a clip: an empty loss list means the
bake is complete; a loss is a named, deliberate gap, never silent.

## Notes

- Transcode is deterministic: the same input bytes produce the
  same `rigHash` and byte-identical clips (the selftest's
  twin-run control proves this on every run).
- CLI equivalent: `spina transcode <file> <outdir>`. The TUI's
  `t` key transcodes the selected file into
  `<dir>/spina-out/<stem>/`.
- To score a transcode tree against Spine-editor oracle exports,
  use the `compare` tool (see the spina-verify skill).
