use std::fs;
use std::path::{Path, PathBuf};
use crate::error::ConfigError;
use crate::model::AppConfig;

/// Application directory name under XDG config and `/etc`.
pub const APP_DIR_NAME: &str = "syncroinput";

/// Default configuration file name.
pub const CONFIG_FILE_NAME: &str = "config.toml";

/// Resolves the default distro-agnostic configuration directory.
///
/// Order of precedence:
/// 1. `$XDG_CONFIG_HOME/syncroinput`
/// 2. `$HOME/.config/syncroinput`
/// 3. `/etc/syncroinput`
pub fn default_config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join(APP_DIR_NAME);
    }

    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home).join(".config").join(APP_DIR_NAME);
    }

    PathBuf::from("/etc").join(APP_DIR_NAME)
}

/// Returns the default path to `config.toml`.
pub fn default_config_path() -> PathBuf {
    default_config_dir().join(CONFIG_FILE_NAME)
}

/// Parses and validates an [`AppConfig`] from a TOML string.
pub fn load_from_str(raw: &str) -> Result<AppConfig, ConfigError> {
    let config: AppConfig = toml::from_str(raw)?;
    config.validate()?;
    Ok(config)
}

/// Reads, parses, and validates an [`AppConfig`] from disk.
pub fn load_from_file(path: &Path) -> Result<AppConfig, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    load_from_str(&raw)
}

/// Validates and writes an [`AppConfig`] to disk as pretty-printed TOML.
///
/// Missing parent directories are created automatically.
pub fn save_to_file(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    config.validate()?;
    let encoded = toml::to_string_pretty(config)?;

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    fs::write(path, encoded).map_err(|source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    })
}
