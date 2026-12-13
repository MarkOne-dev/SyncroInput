use syncro_config::{AppConfig, PeerConfig};

/// Raw string values collected from the GUI configuration form inputs.
pub struct ConfigFormValues {
    pub node_name: String,
    pub bind_address: String,
    pub tcp_port: String,
    pub udp_port: String,
    pub heartbeat_interval_ms: String,
    pub heartbeat_timeout_ms: String,
    pub switch_hotkey: String,
    pub panic_hotkey: String,
    pub switch_cooldown_ms: String,
    pub clipboard_enabled: bool,
    pub clipboard_max_bytes: String,
    pub trust_on_first_use: bool,
}

/// Parses and validates raw form strings on top of `base`, returning an updated [`AppConfig`].
pub fn build_config(base: &AppConfig, values: ConfigFormValues) -> Result<AppConfig, String> {
    let mut updated = base.clone();
    updated.node_name = values.node_name.trim().to_owned();
    updated.network.bind_address = values.bind_address.trim().to_owned();
    updated.network.tcp_port = values
        .tcp_port
        .trim()
        .parse::<u16>()
        .map_err(|_| "TCP port must be a number between 1 and 65535.".to_owned())?;
    updated.network.udp_port = values
        .udp_port
        .trim()
        .parse::<u16>()
        .map_err(|_| "UDP port must be a number between 1 and 65535.".to_owned())?;
    updated.network.heartbeat_interval_ms = values
        .heartbeat_interval_ms
        .trim()
        .parse::<u64>()
        .map_err(|_| "Heartbeat interval must be a positive integer (ms).".to_owned())?;
    updated.network.heartbeat_timeout_ms = values
        .heartbeat_timeout_ms
        .trim()
        .parse::<u64>()
        .map_err(|_| "Heartbeat timeout must be a positive integer (ms).".to_owned())?;

    updated.input.switch_hotkey = values.switch_hotkey.trim().to_owned();
    updated.input.panic_hotkey = values.panic_hotkey.trim().to_owned();
    updated.input.switch_cooldown_ms = values
        .switch_cooldown_ms
        .trim()
        .parse::<u64>()
        .map_err(|_| "Switch cooldown must be a non-negative integer (ms).".to_owned())?;

    updated.clipboard.enabled = values.clipboard_enabled;
    updated.clipboard.max_bytes = values
        .clipboard_max_bytes
        .trim()
        .parse::<usize>()
        .map_err(|_| "Clipboard max size must be a positive integer (bytes).".to_owned())?;

    updated.security.trust_on_first_use = values.trust_on_first_use;
    updated.validate().map_err(|err| err.to_string())?;
    Ok(updated)
}

/// Parses and validates a new peer entry from raw GUI input strings.
pub fn build_peer(name: &str, address: &str, port: &str) -> Result<PeerConfig, String> {
    let tcp_port = match port.trim().parse::<u16>() {
        Ok(value) if value > 0 => value,
        _ => return Err("Peer TCP port must be a number between 1 and 65535.".to_owned()),
    };
    let name = name.trim().to_owned();
    let address = address.trim().to_owned();
    if name.is_empty() || address.is_empty() {
        return Err("Peer name and IP/hostname are required.".to_owned());
    }
    Ok(PeerConfig {
        name,
        address,
        tcp_port,
    })
}
