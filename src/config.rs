//! XDG config file for spina (Owner ruling 2026-12-15).
//!
//! Spina reads `$XDG_CONFIG_HOME/spina/spina.toml` (the config home
//! falls back to `$HOME/.config` when the variable is unset or
//! empty). A missing file is not an error: the compiled defaults
//! apply. A present file must parse, else startup fails naming the
//! file. Precedence is always verb argument / environment > config
//! file > compiled default.
//!
//! Keys:
//! - `a2a_bind` — loopback bind for the A2A face (the `a2a` and
//!   `serve` verbs, and the URL the `card` verb stamps). The verb's
//!   positional bind argument wins over this key. Compiled default:
//!   [`crate::a2a::DEFAULT_BIND`].
//! - `debug` — when true, enables the `SPN_DEBUG` skeleton-reader
//!   diagnostics unless `SPN_DEBUG` is already set in the
//!   environment (the environment wins either way it is set).

use std::path::PathBuf;

/// The config file's contents: every key optional, absence means
/// "fall through to the next precedence level".
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileConfig {
    pub a2a_bind: Option<String>,
    pub debug: Option<bool>,
}

/// Resolve the config file path: `$XDG_CONFIG_HOME/spina/spina.toml`,
/// the config home falling back to `$HOME/.config`. `None` when
/// neither variable names a home.
pub fn config_file_path(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    let non_empty = |value: Option<&str>| value.filter(|text| !text.is_empty()).map(PathBuf::from);
    let base =
        non_empty(xdg_config_home).or_else(|| non_empty(home).map(|home| home.join(".config")))?;
    Some(base.join("spina").join("spina.toml"))
}

/// Parse config file text; malformed content is an error naming the
/// file, never a silent fall-through.
pub fn parse_file(text: &str) -> Result<FileConfig, String> {
    toml::from_str(text).map_err(|error| format!("spina.toml: {error}"))
}

/// Load the config file for this process: resolve the path from the
/// environment, read it if it exists. A missing file yields the
/// empty config; a present file that cannot be read or parsed is a
/// startup error naming the path.
pub fn load() -> Result<FileConfig, String> {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    let Some(path) = config_file_path(xdg.as_deref(), home.as_deref()) else {
        return Ok(FileConfig::default());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_file(&text).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// The effective A2A bind: the verb's positional argument when given,
/// else the config file's `a2a_bind`, else the compiled default.
pub fn effective_bind<'a>(arg: Option<&'a str>, file: &'a FileConfig) -> &'a str {
    arg.or(file.a2a_bind.as_deref())
        .unwrap_or(crate::a2a::DEFAULT_BIND)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_config_file_path_resolution() {
        assert_eq!(
            config_file_path(Some("/xdg"), Some("/h")),
            Some(PathBuf::from("/xdg/spina/spina.toml"))
        );
        assert_eq!(
            config_file_path(None, Some("/h")),
            Some(PathBuf::from("/h/.config/spina/spina.toml"))
        );
        assert_eq!(
            config_file_path(Some(""), Some("/h")),
            Some(PathBuf::from("/h/.config/spina/spina.toml"))
        );
        assert_eq!(config_file_path(None, None), None);
    }

    #[test]
    fn ok_parse_file_round_trip_and_refusals() {
        let parsed = parse_file("a2a_bind = \"127.0.0.1:9999\"\ndebug = true\n").expect("parse");
        assert_eq!(parsed.a2a_bind.as_deref(), Some("127.0.0.1:9999"));
        assert_eq!(parsed.debug, Some(true));
        assert_eq!(parse_file("").expect("empty"), FileConfig::default());
        assert!(parse_file("a2a_bind = 42\n").is_err());
        assert!(parse_file("bogus_key = 1\n").is_err());
    }

    #[test]
    fn ok_effective_bind_precedence() {
        let file = FileConfig {
            a2a_bind: Some("127.0.0.1:9999".to_string()),
            debug: None,
        };
        assert_eq!(
            effective_bind(Some("127.0.0.1:1111"), &file),
            "127.0.0.1:1111"
        );
        assert_eq!(effective_bind(None, &file), "127.0.0.1:9999");
        assert_eq!(
            effective_bind(None, &FileConfig::default()),
            crate::a2a::DEFAULT_BIND
        );
    }
}
