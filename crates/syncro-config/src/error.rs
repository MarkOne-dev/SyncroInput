use std::path::PathBuf;
use thiserror::Error;

/// Errors returned when loading, saving, or validating SyncroInput configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed to read or write a configuration file.
    #[error("failed to access configuration file '{path}': {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying OS I/O error.
        source: std::io::Error,
    },
    /// Failed to deserialize TOML configuration content.
    #[error("failed to parse configuration TOML: {0}")]
    Parse(#[from] toml::de::Error),
    /// Failed to serialize configuration into TOML.
    #[error("failed to serialize configuration TOML: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// Semantic validation failed on one or more configuration fields.
    #[error("invalid configuration: {0}")]
    Validation(String),
}
