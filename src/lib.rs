//! spina — clean-room Spine skeleton/animation transcoder.
//!
//! One library, four faces: the CLI (src/main.rs), the MCP server
//! (src/mcp.rs, modern era only), the A2A server (src/a2a.rs), and
//! the TUI (src/tui.rs). Every face drives the same operations in
//! [`ops`]; no face carries its own fork of an operation.

pub mod a2a;
pub mod app;
pub mod card;
pub mod config;
pub mod emit;
pub mod guard;
pub mod mcp;
pub mod model;
pub mod ops;
pub mod pose;
pub mod read_json;
pub mod read_skel;
pub mod tui;
