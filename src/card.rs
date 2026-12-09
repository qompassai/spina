//! Derived artefacts: the agent card and the registry manifest.
//!
//! Per the estate repo standard's derivation clause, the card and
//! `server.json` are generated from the server's real surface —
//! the live tool list in src/mcp.rs and the crate metadata — never
//! hand-maintained. `spina card` prints the card; the release gate
//! diffs the committed card against this generator's output. The
//! A2A server serves the same card with its own interface URL
//! stamped in.

use serde_json::{Value, json};

use crate::mcp;

/// The generated-from stamp both artefacts carry (standard §5).
fn generated_from() -> Value {
    json!({
        "sourceCommit": env!("SPINA_SOURCE_COMMIT"),
        "date": env!("SPINA_BUILD_DATE"),
        "generator": "spina card (in-tree generator, from live tools/list)"
    })
}

/// Tool names from the live tool list, in list order.
fn live_tool_names() -> Vec<String> {
    let list = mcp::tools_list_json();
    list["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The card's `skills[]`: the live tools grouped into named
/// capabilities. A tool the grouping does not know lands in the
/// full-surface group, so the card can never silently omit a tool
/// the server actually exposes.
fn card_skills() -> Value {
    let groups: [(&str, &str, &str, &[&str]); 2] = [
        (
            "census-and-transcode",
            "Census and transcode",
            "Read census and structural inspection of Spine skeletons, and full transcodes into the estate rig format plus torogao-motion-clip/2 clips (spina census, inspect, transcode).",
            &["census", "inspect", "transcode"],
        ),
        (
            "verify-and-compare",
            "Verify and compare",
            "Verifier-clause checks on a skeleton, independent-oracle bone-name comparison, the gate_compare surface against Spine-editor oracle exports, and the selftest positive controls (spina verify, oracle, compare, selftest).",
            &["verify", "oracle", "compare", "selftest"],
        ),
    ];
    let names = live_tool_names();
    let mut skills: Vec<Value> = Vec::new();
    let mut grouped: Vec<&str> = Vec::new();
    for (id, name, description, members) in groups {
        let present: Vec<&str> = members
            .iter()
            .copied()
            .filter(|m| names.iter().any(|n| n == m))
            .collect();
        if present.is_empty() {
            continue;
        }
        grouped.extend(present.iter().copied());
        skills.push(json!({
            "id": id,
            "name": name,
            "description": description,
            "tags": ["spine", "transcode", "animation"],
            "tools": present
        }));
    }
    let rest: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !grouped.contains(n))
        .collect();
    if !rest.is_empty() {
        skills.push(json!({
            "id": "full-surface",
            "name": "Full surface",
            "description": "Every remaining tool the server exposes.",
            "tags": ["spine"],
            "tools": rest
        }));
    }
    Value::Array(skills)
}

/// The agent card (the D-1606/D-1607 profile). `a2a_url` is the
/// A2A interface's public URL; the committed card carries the
/// default bind, and the A2A server re-stamps its own when serving.
pub fn agent_card(a2a_url: Option<&str>) -> Value {
    let a2a_url = a2a_url.unwrap_or(crate::a2a::DEFAULT_URL);
    json!({
        "name": "Spina",
        "description": "Clean-room Spine skeleton/animation transcoder: reads Spine .skel/.json skeletons (3.6-4.3) into the estate model and emits the estate rig format plus torogao-motion-clip/2 clips. Estate-authored; no Esoteric code. This card is a discovery record and capability manifest for catalogues, registries, and client-config generators; Spina speaks MCP over stdio (modern era only, 2026-07-28) and A2A over HTTP JSON-RPC.",
        "provider": {"organization": "Qompass AI", "url": "https://qompass.ai"},
        "version": env!("CARGO_PKG_VERSION"),
        "documentationUrl": "https://github.com/qompassai/spina",
        "defaultInputModes": ["application/json"],
        "defaultOutputModes": ["application/json"],
        "capabilities": {
            "streaming": false,
            "pushNotifications": false,
            "extensions": [{
                "uri": "https://qompass.ai/extensions/mcp-interface/v1",
                "description": "Spina's primary face is an MCP server over stdio (modern era only). The params carry the invocation facts a client-config generator needs to wire the server from the card alone. Spina also speaks A2A: the JSON-RPC interface in supportedInterfaces accepts message/send tasks whose data part names an MCP tool ({tool, arguments}); the same operations back both faces.",
                "required": false,
                "params": {
                    "implementation": "mcp",
                    "interface": "mcp",
                    "invocation": {
                        "command": "spina",
                        "args": ["mcp"],
                        "transport": "stdio",
                        "protocolEra": "2026-07-28"
                    },
                    "registryName": "ai.qompass/spina",
                    "generatedFrom": generated_from()
                }
            }]
        },
        "supportedInterfaces": [
            {
                "url": "spina mcp (stdio)",
                "protocolBinding": "https://qompass.ai/extensions/mcp-interface/v1",
                "protocolVersion": "1.0"
            },
            {
                "url": a2a_url,
                "protocolBinding": "JSON-RPC",
                "protocolVersion": "1.0"
            }
        ],
        "skills": card_skills()
    })
}

/// The MCP Registry manifest (repo-root `server.json`), generated
/// from the same facts as the card.
pub fn server_json() -> Value {
    json!({
        "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
        "name": "ai.qompass/spina",
        "title": "Spina",
        "description": "Clean-room Spine skeleton/animation transcoder to the estate rig format and torogao-motion-clip/2. MCP server (modern era only, 2026-07-28) with an A2A face; the CLI surface (census/transcode/verify/oracle/selftest) is preserved whole.",
        "version": env!("CARGO_PKG_VERSION"),
        "repository": {"source": "github", "url": "https://github.com/qompassai/spina"},
        "websiteUrl": "https://qompass.ai/solutions/mcp-servers/",
        "packages": [{
            "registryType": "cargo",
            "identifier": "spina",
            "version": env!("CARGO_PKG_VERSION"),
            "transport": {"type": "stdio"}
        }],
        "_meta": {
            "io.modelcontextprotocol.registry/publisher-provided": {
                "ai.qompass/generated-from": generated_from(),
                "ai.qompass/identity": {
                    "publisher": "Qompass AI",
                    "about": "https://qompass.ai/about",
                    "contact": "mailto:map@qompass.ai",
                    "githubOrganization": "https://github.com/qompassai",
                    "githubMaintainer": "https://github.com/PhaedrusFlow",
                    "cratesIoMaintainer": "https://crates.io/users/PhaedrusFlow",
                    "orcid": "https://orcid.org/0000-0002-0302-4812",
                    "mcpCatalog": "https://qompass.ai/solutions/mcp-servers/",
                    "zenodoCommunity": "https://zenodo.org/communities/qompassai"
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_covers_every_live_tool() {
        let card = agent_card(None);
        let names = live_tool_names();
        assert_eq!(names.len(), crate::mcp::TOOL_NAMES.len());
        let mut covered: Vec<String> = Vec::new();
        for skill in card["skills"].as_array().unwrap() {
            for t in skill["tools"].as_array().unwrap() {
                covered.push(t.as_str().unwrap().to_string());
            }
        }
        covered.sort();
        let mut want = names.clone();
        want.sort();
        assert_eq!(covered, want);
    }

    #[test]
    fn card_is_not_pending_and_names_both_faces() {
        let card = agent_card(None);
        let text = card.to_string();
        assert!(!text.contains("\"pending\""));
        assert!(text.contains("2026-07-28"));
        assert_eq!(card["supportedInterfaces"].as_array().unwrap().len(), 2);
    }
}
