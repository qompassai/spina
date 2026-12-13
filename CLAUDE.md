# CLAUDE.md — Qompass/spina

`AGENTS.md` in this repo is the primary instruction file. Read it
first, together with `.ai/memory/INDEX.md` and
`.ai/memory/current.md` at session start. This file only adds
Claude Code notes specific to spina.

## What this repo is

A clean-room Spine skeleton/animation transcoder, estate-authored
with no Esoteric code. It reads Spine `.skel` / `.json` skeletons
(versions 3.6–4.3) into the estate model and emits the estate rig
format plus `torogao-motion-clip/2` clips. The same surface is
exposed as a CLI (`census`, `transcode`, `verify`, `oracle`,
`selftest`) and as an MCP server (`ai.qompass/spina`, rmcp pinned
at the fleet version, modern MCP era only).

## Claude Code notes

- Three in-repo skills document the surface and are the starting
  point for any task here: `skills/spina-census`,
  `skills/spina-transcode`, and `skills/spina-verify`.
- Clean-room discipline is the licence boundary: work from the
  file-format evidence and the reader's own census, never from
  Esoteric source. Typed losses per animation are part of the
  transcode output — surface them, do not silently drop data to
  make a transcode look complete.
- Verification is proof-shaped: `selftest` runs the
  verifier-clause positive controls, `verify` checks FK/deform/
  bake agreement, and `oracle` compares bone names against an
  independent export. A reader change is not done on a parse
  success alone.
- Per `AGENTS.md`: discovery metadata (`.well-known/`,
  `server.json`) is generated from the real surface at release
  time and gated against live `tools/list`; do not hand-edit it
  out of sync.
