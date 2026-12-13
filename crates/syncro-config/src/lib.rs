//! Configuration schema, validation, and XDG-aware TOML persistence for SyncroInput.

mod error;
mod io;
mod model;

pub use error::ConfigError;
pub use io::{
    APP_DIR_NAME, CONFIG_FILE_NAME, default_config_dir, default_config_path, load_from_file,
    load_from_str, save_to_file,
};
pub use model::{
    AppConfig, ClipboardConfig, DEFAULT_HEARTBEAT_INTERVAL_MS, DEFAULT_HEARTBEAT_TIMEOUT_MS,
    DEFAULT_MAX_CLIPBOARD_BYTES, DEFAULT_PANIC_HOTKEY, DEFAULT_SWITCH_HOTKEY, DEFAULT_TCP_PORT,
    DEFAULT_UDP_PORT, InputConfig, NetworkConfig, NodeRole, PeerConfig, PeerPosition,
    SecurityConfig,
};
