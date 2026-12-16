//! The TUI: spina's hand surface (ratatui), driving the same
//! `ops` functions as the CLI, the MCP tools, and the A2A tasks —
//! no TUI-only operation logic.
//!
//! Layout: a file list (`.skel`/`.json` in a directory) on the
//! left; the selected file's census + inspection, or its verify
//! report, on the right. Keys: `j`/`k` or arrows move, `Tab`
//! switches census/verify, `t` transcodes the selection into
//! `<dir>/spina-out/<stem>/`, `r` rescans, `q` quits.
//!
//! Headless gate: `spina tui --dump-frame <dir>` renders the
//! initial frame through ratatui's TestBackend and prints it as
//! text, so the TUI's render is mechanically checkable without a
//! terminal or an eye.

use std::path::{Path, PathBuf};

use ratatui::backend::{CrosstermBackend, TestBackend};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};
use ratatui::Terminal;
use serde_json::Value;

use crate::ops;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Census,
    Verify,
}

struct App {
    dir: PathBuf,
    files: Vec<PathBuf>,
    selected: usize,
    view: View,
    census: Option<Value>,
    inspect: Option<Value>,
    verify: Option<Value>,
    status: String,
}

fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "skel" || x == "json"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

impl App {
    fn new(dir: &Path) -> App {
        let files = scan_dir(dir);
        let mut app = App {
            dir: dir.to_path_buf(),
            files,
            selected: 0,
            view: View::Census,
            census: None,
            inspect: None,
            verify: None,
            status: "j/k move · Tab census/verify · t transcode · r rescan · q quit".to_string(),
        };
        app.load_selected();
        app
    }

    fn selected_path(&self) -> Option<String> {
        self.files
            .get(self.selected)
            .map(|p| p.to_string_lossy().to_string())
    }

    fn load_selected(&mut self) {
        self.verify = None;
        match self.selected_path() {
            Some(path) => {
                self.census = Some(ops::census_one(&path));
                self.inspect = ops::inspect_file(&path).ok();
            }
            None => {
                self.census = None;
                self.inspect = None;
            }
        }
    }

    fn move_selection(&mut self, delta: i64) {
        if self.files.is_empty() {
            return;
        }
        let last = self.files.len() as i64 - 1;
        let next = (self.selected as i64 + delta).clamp(0, last);
        if next != self.selected as i64 {
            self.selected = next as usize;
            self.load_selected();
        }
    }

    fn run_verify(&mut self) {
        if let Some(path) = self.selected_path() {
            self.view = View::Verify;
            self.status = match ops::verify_file(&path) {
                Ok(report) => {
                    self.verify = Some(report);
                    format!("verify: {path}")
                }
                Err(e) => format!("verify refused: {e}"),
            };
        }
    }

    fn run_transcode(&mut self) {
        if let Some(path) = self.selected_path() {
            let stem = Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "skeleton".to_string());
            let outdir = self.dir.join("spina-out").join(&stem);
            self.status = match ops::transcode_file(&path, &outdir.to_string_lossy()) {
                Ok(summary) => format!(
                    "transcoded → {} (rig {})",
                    outdir.display(),
                    summary["rigHash"].as_str().unwrap_or("?")
                ),
                Err(e) => format!("transcode refused: {e}"),
            };
        }
    }

    fn detail_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        match self.view {
            View::Census => {
                if let Some(c) = &self.census {
                    if c["ok"].as_bool() == Some(true) {
                        lines.push(format!(
                            "version {} · {} bytes · sha256 {}",
                            c["version"].as_str().unwrap_or("?"),
                            c["bytes"],
                            c["sha256"].as_str().unwrap_or("?")
                        ));
                        lines.push(format!(
                            "bones {} · slots {} · skins {} · animations {}",
                            c["bones"], c["slots"], c["skins"], c["animations"]
                        ));
                        lines.push(format!(
                            "ik {} · transform {} · path {} · physics {} · slider {} · events {}",
                            c["ik"],
                            c["transform"],
                            c["path"],
                            c["physics"],
                            c["slider"],
                            c["events"]
                        ));
                        if let Some(names) = c["animNames"].as_array() {
                            let names: Vec<&str> = names.iter().filter_map(Value::as_str).collect();
                            lines.push(format!("animations: {}", names.join(", ")));
                        }
                    } else {
                        lines.push(format!(
                            "refused: {}",
                            c["error"].as_str().unwrap_or("unknown refusal")
                        ));
                    }
                }
                if let Some(insp) = &self.inspect {
                    lines.push(String::new());
                    lines.push("bones:".to_string());
                    if let Some(bones) = insp["bones"].as_array() {
                        for b in bones.iter().take(24) {
                            lines.push(format!(
                                "  {} ← {}",
                                b["name"].as_str().unwrap_or("?"),
                                b["parent"].as_str().unwrap_or("·")
                            ));
                        }
                        if bones.len() > 24 {
                            lines.push(format!("  … {} more", bones.len() - 24));
                        }
                    }
                }
            }
            View::Verify => match &self.verify {
                Some(report) => {
                    lines.push(format!(
                        "version {} · bones {} · slots {}",
                        report["version"].as_str().unwrap_or("?"),
                        report["bones"],
                        report["slots"]
                    ));
                    if let Some(anims) = report["animations"].as_array() {
                        for a in anims {
                            lines.push(format!(
                                "{}: fk {} checks (max err {:.4}, {} skipped) · deform {} checks (max err {:.4}) · bake max pos err {:.4}",
                                a["animation"].as_str().unwrap_or("?"),
                                a["fkChecks"],
                                a["fkMaxErr"].as_f64().unwrap_or(0.0),
                                a["fkSkippedBones"],
                                a["deformChecks"],
                                a["deformMaxErr"].as_f64().unwrap_or(0.0),
                                a["bakeMaxPosErr"].as_f64().unwrap_or(0.0)
                            ));
                        }
                    }
                }
                None => lines.push("press v to run verify on the selection".to_string()),
            },
        }
        if lines.is_empty() {
            lines.push("no skeleton files in this directory".to_string());
        }
        lines
    }
}

fn draw(frame: &mut ratatui::Frame, app: &App) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(frame.area());
    let title = Paragraph::new(Line::from(vec![
        Span::styled("spina", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(format!(
            " — {} · {} file(s) · {}",
            app.dir.display(),
            app.files.len(),
            match app.view {
                View::Census => "census",
                View::Verify => "verify",
            }
        )),
    ]))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title("Spine transcoder"),
    );
    frame.render_widget(title, rows[0]);

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(rows[1]);
    let items: Vec<ListItem> = app
        .files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let marker = if i == app.selected { "▸ " } else { "  " };
            ListItem::new(format!("{marker}{name}"))
        })
        .collect();
    let list = List::new(items).block(Block::default().borders(Borders::ALL).title("Files"));
    frame.render_widget(list, cols[0]);

    let detail = Paragraph::new(
        app.detail_lines()
            .into_iter()
            .map(Line::from)
            .collect::<Vec<_>>(),
    )
    .wrap(Wrap { trim: false })
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(match app.view {
                View::Census => "Census / inspect",
                View::Verify => "Verify",
            }),
    );
    frame.render_widget(detail, cols[1]);

    frame.render_widget(Paragraph::new(app.status.clone()), rows[2]);
}

/// Render the initial frame as plain text (the headless gate).
pub fn dump_frame(dir: &str) -> Result<String, String> {
    let app = App::new(Path::new(dir));
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).map_err(|e| format!("SPN-TUI: {e}"))?;
    terminal
        .draw(|f| draw(f, &app))
        .map_err(|e| format!("SPN-TUI: {e}"))?;
    let buffer = terminal.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok(out)
}

/// Run the interactive TUI on the terminal.
pub fn run(dir: &str) -> Result<(), String> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind};
    use crossterm::terminal::{
        disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
    };
    use crossterm::ExecutableCommand;

    let mut app = App::new(Path::new(dir));
    enable_raw_mode().map_err(|e| format!("SPN-TUI: {e}"))?;
    let mut stdout = std::io::stdout();
    let run_result = (|| -> Result<(), String> {
        stdout
            .execute(EnterAlternateScreen)
            .map_err(|e| format!("SPN-TUI: {e}"))?;
        let backend = CrosstermBackend::new(std::io::stdout());
        let mut terminal = Terminal::new(backend).map_err(|e| format!("SPN-TUI: {e}"))?;
        loop {
            terminal
                .draw(|f| draw(f, &app))
                .map_err(|e| format!("SPN-TUI: {e}"))?;
            match event::read().map_err(|e| format!("SPN-TUI: {e}"))? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('j') | KeyCode::Down => app.move_selection(1),
                    KeyCode::Char('k') | KeyCode::Up => app.move_selection(-1),
                    KeyCode::Tab => {
                        app.view = match app.view {
                            View::Census => View::Verify,
                            View::Verify => View::Census,
                        };
                        if app.view == View::Verify && app.verify.is_none() {
                            app.run_verify();
                        }
                    }
                    KeyCode::Char('v') => app.run_verify(),
                    KeyCode::Char('t') => app.run_transcode(),
                    KeyCode::Char('r') => {
                        app.files = scan_dir(&app.dir);
                        app.selected = 0;
                        app.load_selected();
                        app.status = "rescanned".to_string();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(())
    })();
    let _ = stdout.execute(LeaveAlternateScreen);
    let _ = disable_raw_mode();
    run_result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_frame_renders_header_and_empty_state() {
        let dir = std::env::temp_dir().join("spina-tui-test-empty");
        let _ = std::fs::create_dir_all(&dir);
        let text = dump_frame(&dir.to_string_lossy()).unwrap();
        assert!(
            text.contains("spina"),
            "frame must carry the title:\n{text}"
        );
        assert!(
            text.contains("Files"),
            "frame must carry the file pane:\n{text}"
        );
        assert!(
            text.contains("no skeleton files"),
            "empty dir must render its empty state:\n{text}"
        );
    }

    #[test]
    fn initial_frame_lists_a_skeleton_file() {
        let dir = std::env::temp_dir().join("spina-tui-test-one");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(
            dir.join("mini.json"),
            r#"{"skeleton":{"spine":"4.2.38"},"bones":[{"name":"root"}]}"#,
        )
        .unwrap();
        let text = dump_frame(&dir.to_string_lossy()).unwrap();
        assert!(
            text.contains("mini.json"),
            "frame must list the file:\n{text}"
        );
        assert!(
            text.contains("4.2.38"),
            "frame must show its census:\n{text}"
        );
    }
}
