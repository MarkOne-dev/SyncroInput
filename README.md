<p align="center">
  <img src="packaging/assets/syncroinput.svg" alt="SyncroInput Logo" width="112" height="112" />
</p>

<h1 align="center">SyncroInput</h1>

<p align="center">
  Ultra-low-latency, peer-to-peer software KVM for Linux — operating below X11 and Wayland via <code>evdev</code> and <code>uinput</code>, with an encrypted hybrid TCP/UDP protocol and a native GPUI desktop interface.
</p>

<p align="center">
  <a href="LICENSE-MIT"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" /></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-informational.svg" />
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-orange.svg" />
</p>

---

## Features

- **Display-server independent (`evdev` + `uinput`)**: Captures physical keyboard and mouse events directly from the kernel with exclusive grab (`EVIOCGRAB`) and injects them into a virtual USB-like device on the remote host — preserving native shortcuts (`Super`, tiling WM bindings, etc.) across X11 and Wayland.
- **Bidirectional peer-to-peer daemon (`syncrod`)**: Both machines run the exact same binary and dynamically switch roles (`Idle`, `Sending`, `Receiving`).
- **Hybrid encrypted transport**:
  - **TCP (`TCP_NODELAY`)** for control messages, heartbeats, keys, mouse buttons, and scroll events (prevents stuck keys).
  - **UDP** for high-frequency relative pointer deltas (`EV_REL`) with zero head-of-line blocking.
  - **ChaCha20-Poly1305 AEAD** across both channels with forward-secret **X25519** session keys signed by persistent **Ed25519** node identities.
- **Zero-copy-paste LAN Radar & SAS pairing**: Distro-agnostic UDP multicast discovery (`239.255.77.77:24802`) paired with a **6-digit Short Authentication String (SAS)** confirmation prompt to resist MITM attacks on local Wi-Fi.
- **Built-in failsafes**: Automatic `EVIOCGRAB` release and synthetic release of stuck keys/buttons on disconnect, heartbeat timeout, or emergency panic hotkey (`Ctrl+Alt+Shift+Escape`).
- **Native desktop GUI (`syncro-gui`)**: Built with **GPUI Kit (`0.13.0`)** featuring a live animated LAN radar, light/dark theme switcher, contextual header actions, and full configuration via local Unix Domain Socket IPC (no terminal editing required).

## Architecture

SyncroInput is organized as a modular Cargo workspace:

```text
crates/
├── syncro-protocol   # Zero-dependency binary wire protocol & compact event codecs
├── syncro-config     # XDG-aware TOML configuration schema & validation
├── syncro-crypto     # Ed25519 identity, TOFU known_peers, SAS code, X25519 + ChaCha20-Poly1305
├── syncro-input      # Linux evdev discovery/grab, hotkey matcher, uinput virtual device
├── syncro-net        # Encrypted TCP_NODELAY + AEAD UDP channels, handshake, LAN multicast radar
├── syncro-core       # Deterministic state machine, cooldown, failsafes, extension ports
├── syncro-ipc        # Local Unix Domain Socket JSON-line IPC contract
├── syncro-daemon     # Background daemon binary (`syncrod`)
└── syncro-gui        # Unprivileged GPUI Kit desktop application (`syncro-gui`)
```

`syncrod` and `syncro-gui` run as **separate processes**: closing the GUI window leaves `syncrod` active in the background.

## Requirements

- Linux kernel with `evdev` and `uinput` support.
- Rust **1.100+** (edition 2024) to build from source (required by `gpui-kit 0.13.0`).

## Installation

Run the distro-agnostic installer:

```bash
./packaging/install.sh
```

This builds `syncrod` and `syncro-gui` in release mode and installs:
- Binaries to `/usr/local/bin/`
- `udev` rule to `/etc/udev/rules.d/99-syncroinput.rules` (and reloads `udev`)
- Your user into the `input` group
- `systemd` user unit to `/usr/lib/systemd/user/syncroinput.service`
- Scalable SVG icon and freedesktop `.desktop` launcher

Then:
1. **Log out and log back in** (or reboot) so the `input` group takes effect.
2. Enable and start the background daemon:
   ```bash
   systemctl --user enable --now syncroinput.service
   ```
3. Launch **SyncroInput** from your application menu (or run `syncro-gui`).

## Quick Start

1. Open **SyncroInput** on both Linux machines connected to the same local network.
2. Give each machine a unique **Node Name** under **Network & Security**.
3. On **Overview**, click the remote machine on the **Nearby Devices Radar**.
4. Verify that the **6-digit SAS code** matches on both screens and click **Confirm & Pair**.
5. Switch control with **`Ctrl+Alt+S`** (or **Switch Control**).
6. Emergency release at any time with **`Ctrl+Alt+Shift+Escape`** (or **Release Control**).

## Development

```bash
cargo test --workspace --exclude syncro-gui
cargo clippy --workspace --all-targets -- -D warnings
```

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.
