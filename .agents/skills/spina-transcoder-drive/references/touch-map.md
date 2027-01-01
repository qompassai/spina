# Touch map — spina-transcoder-drive

What this skill touches across the estate. Paths use
$-variable form wherever a variable form exists
(path-variable convention, 2026-12-20) and are machine-named
(hatch / primo) where a concrete path remains. Refreshed
2026-12-20 with the spina 0.2.0 two-face skill update: the
MCP face is now named in the bundle text, where the earlier
extraction (same date, from the 0.1.0-era text) found none.

mcp_servers:
  - spina (ai.qompass/spina, 0.2.0) — primo /opt/spina/bin/spina, args ["mcp"], stdio, protocol era 2026-07-28
mcp_tools:
  - census
  - inspect
  - transcode
  - verify
  - oracle
  - compare
  - selftest
binaries:
  - spina (primo /opt/spina/bin/spina, 0.2.0, sha256 7827e38d…)
paths_read:
  - /opt/spina/ (machine: primo)
  - /opt/spina/bin/spina (machine: primo)
  - /opt/spina/specs/README.md (machine: primo)
  - /opt/spina/specs/server.json (machine: primo)
  - /opt/spina/specs/agent-card.json (machine: primo)
  - /opt/spina/tools/gate_compare.py (machine: primo)
  - /opt/spine-transcode (machine: primo; retired location, empty shells)
paths_written:
  - transcode outdir artefacts (rig.json, clips/*.clip.json, clips/*.sidecar.json, summary.json) at the caller's chosen outdir, via CLI or MCP transcode
processes_services:
  - spina mcp — stdio MCP server (per-client process)
  - spina a2a / spina serve — A2A HTTP JSON-RPC on 127.0.0.1:8731 (machine: primo)
  - spina tui — interactive terminal UI (requires a tty)
sibling_skills:
  - fleet-census-reconcile (SK-0245)
external_services:
  - none

provenance:
  generated_from: bundle text + live probes of the installed binary (tools-list, card, selftest, MCP tools/list, A2A listener)
  sources: SKILL.md; primo /opt/spina live probe 2026-12-20
  date: 2026-12-20
  verification: live-probed at the spina Option B refresh (supersedes the same-day text-extracted map)

provisioning:
  generated: 2026-12-20, skill-flakes tranche, from this map's binaries field
  rows:
    - binary: spina
      provisioned_by: mcp-server
      note: estate spina binary of record (/opt/spina)
