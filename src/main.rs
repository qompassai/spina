//! spina CLI: census / transcode / verify / oracle / selftest, plus
//! the server and TUI faces (mcp / a2a / serve / tui) and the
//! derived-artefact verbs (tools-list / card). Thin shell over the
//! `spina` library — every verb calls the same `ops` functions the
//! MCP tools, A2A tasks, and TUI drive.

use serde_json::Value;
use spina::ops;
use std::env;
use std::process::exit;

fn print_value(v: &Value, pretty: bool) {
    let text = if pretty {
        serde_json::to_string_pretty(v)
    } else {
        serde_json::to_string(v)
    };
    println!("{}", text.unwrap());
}

fn cmd_selftest() -> i32 {
    let reports = ops::run_selftest();
    let mut failures = 0;
    for r in &reports {
        println!(
            "{} {} — {}",
            if r.ok { "PASS" } else { "FAIL" },
            r.name,
            r.detail
        );
        if !r.ok {
            failures += 1;
        }
    }
    if failures == 0 {
        println!("SELFTEST: ALL PASS");
        0
    } else {
        println!("SELFTEST: {failures} FAILURES");
        1
    }
}

fn main() {
    // XDG config file: under the verb arguments and the environment
    // in precedence; a missing file applies the compiled defaults.
    let file_config = match spina::config::load() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("spina: {e}");
            exit(2);
        }
    };
    // The file's `debug` key drives the SPN_DEBUG diagnostics only
    // when the environment does not already decide them.
    if file_config.debug == Some(true) && env::var_os("SPN_DEBUG").is_none() {
        env::set_var("SPN_DEBUG", "1");
    }
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: spina <census|transcode|verify|oracle|selftest|mcp|a2a|serve|tui|tools-list|card> ..."
        );
        exit(2);
    }
    let rc = match args[1].as_str() {
        "census" => {
            for f in &args[2..] {
                println!("{}", ops::census_one(f));
            }
            0
        }
        "transcode" => {
            if args.len() != 4 {
                eprintln!("usage: spina transcode <file> <outdir>");
                2
            } else {
                match ops::transcode_file(&args[2], &args[3]) {
                    Ok(summary) => {
                        print_value(&summary, false);
                        0
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                }
            }
        }
        "verify" => {
            if args.len() != 3 {
                eprintln!("usage: spina verify <file>");
                2
            } else {
                match ops::verify_file(&args[2]) {
                    Ok(report) => {
                        print_value(&report, true);
                        0
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                }
            }
        }
        "oracle" => {
            if args.len() != 4 {
                eprintln!("usage: spina oracle <file> <dump>");
                2
            } else {
                match ops::oracle_file(&args[2], &args[3]) {
                    Ok(result) => {
                        print_value(&result, true);
                        0
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                }
            }
        }
        "selftest" => cmd_selftest(),
        "tools-list" => {
            print_value(&spina::mcp::tools_list_json(), true);
            0
        }
        "server-json" => {
            print_value(&spina::card::server_json(), true);
            0
        }
        "card" => {
            // The committed card: generated from the live tool list,
            // A2A interface at the effective bind (the A2A server
            // re-stamps its own URL when it serves the card).
            let bind = spina::config::effective_bind(None, &file_config);
            let url = format!("http://{bind}/");
            print_value(&spina::card::agent_card(Some(&url)), true);
            0
        }
        "mcp" => spina::mcp::run_blocking(false, None),
        "a2a" => {
            let bind = args.get(2).map(String::as_str);
            let bind = Some(spina::config::effective_bind(bind, &file_config));
            match spina::a2a::serve(bind) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("spina a2a: {e}");
                    1
                }
            }
        }
        "serve" => {
            let bind = args.get(2).map(String::as_str);
            let bind = Some(spina::config::effective_bind(bind, &file_config));
            spina::mcp::run_blocking(true, bind)
        }
        "tui" => {
            let rest = &args[2..];
            if rest.first().map(String::as_str) == Some("--dump-frame") {
                let dir = rest.get(1).map(String::as_str).unwrap_or(".");
                match spina::tui::dump_frame(dir) {
                    Ok(text) => {
                        print!("{text}");
                        0
                    }
                    Err(e) => {
                        eprintln!("spina tui: {e}");
                        1
                    }
                }
            } else {
                let dir = rest.first().map(String::as_str).unwrap_or(".");
                match spina::tui::run(dir) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("spina tui: {e}");
                        1
                    }
                }
            }
        }
        other => {
            eprintln!("unknown command {other}");
            2
        }
    };
    exit(rc);
}
