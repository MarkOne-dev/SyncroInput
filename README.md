<p align="center">
  <img src="packaging/assets/syncroinput.svg" alt="SyncroInput Logo" width="112" height="112" />
</p>

<h1 align="center">SyncroInput</h1>

<p align="center">
  Ultra-low-latency, peer-to-peer software KVM for Linux — operating below X11 and Wayland via <code>evdev</code> and <code>uinput</code>, with an encrypted hybrid TCP/UDP protocol, mirrored screen layout, clipboard sync, system tray integration, and a native GPUI desktop interface.
</p>

<p align="center">
  <a href="https://github.com/MarkOne-dev/SyncroInput/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/MarkOne-dev/SyncroInput?label=download&color=brightgreen" /></a>
  <a href="LICENSE-MIT"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" /></a>
  <img alt="Platform: Linux" src="https://img.shields.io/badge/platform-Linux-informational.svg" />
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-orange.svg" />
</p>

---

## Features

- **Display-server independent (`evdev` + `uinput`)**: Captures physical keyboard and mouse events directly from the kernel with exclusive grab (`EVIOCGRAB`) and injects them into a virtual USB-like device on the remote host — preserving native shortcuts (`Super`, tiling WM bindings, etc.) across X11 and Wayland.
- **Bidirectional peer-to-peer daemon (`syncrod`) with `Primary` / `Secondary` / `Auto` roles**: Both machines run the same binary. Set one machine as **Primary** (owns the main keyboard and mouse and drives edge switching) and the other automatically becomes **Secondary** (prevents accidental trackpad focus steals).
- **Mirrored screen layout (`LayoutSync`)**: Place the remote screen on the **Left**, **Right**, **Top**, or **Bottom** in one click; the peer automatically receives and saves the mirrored opposite layout in real time.
- **Automatic screen-edge switching**: Move the pointer across the configured edge to hand off control, and back across the opposite edge to return.
- **Clipboard synchronization**: Plain-text UTF-8 clipboard sync with echo-loop suppression on **Wayland** (`wl-clipboard`) and **X11** (`xclip` or `xsel`), running on a background task so it never blocks mouse/keyboard input.
- **System tray icon**: Pure-Rust StatusNotifierItem (`ksni`) tray icon hosted by `syncrod` with live control status and quick actions (**Open SyncroInput**, **Switch Control**, **Release Control**, **Discoverable on LAN**, **Quit**).
- **Hybrid encrypted transport**:
  - **TCP (`TCP_NODELAY`)** with cancel-safe framing for control messages, heartbeats, layout sync, clipboard payloads, keys, mouse buttons, and scroll events.
  - **UDP** with zero-allocation send buffers and `(dx, dy)` batch coalescing for high-frequency relative pointer deltas (`EV_REL`).
  - **ChaCha20-Poly1305 AEAD** across both channels with forward-secret **X25519** session keys signed by persistent **Ed25519** node identities.
- **Zero-copy-paste LAN Radar & SAS pairing**: Discovers nearby machines via UDP multicast (`239.255.77.77:24802`) **and** limited IPv4 broadcast fallback (`255.255.255.255:24802`), paired with a **6-digit Short Authentication String (SAS)** confirmation dialog to resist MITM attacks.
- **Built-in failsafes**: Automatic `EVIOCGRAB` release and synthetic release of stuck keys/buttons on disconnect, heartbeat timeout, or emergency panic hotkey (`Ctrl+Alt+Shift+Escape`).
- **Native desktop GUI (`syncro-gui`)**: Built with **GPUI Kit (`0.13.0`)** featuring a live animated LAN radar, visual 2-monitor layout card, light/dark theme switcher, and full configuration via local Unix Domain Socket IPC (no terminal editing required).

## Architecture

SyncroInput is organized as a modular Cargo workspace:

```text
crates/
├── syncro-protocol   # Zero-dependency binary wire protocol & compact event codecs
├── syncro-config     # XDG-aware TOML configuration schema, roles & validation
├── syncro-crypto     # Ed25519 identity, TOFU known_peers, SAS code, X25519 + ChaCha20-Poly1305
├── syncro-input      # Linux evdev discovery/grab, hotkey matcher, uinput virtual device
├── syncro-net        # Cancel-safe encrypted TCP_NODELAY + AEAD UDP, handshake, LAN radar
├── syncro-core       # Deterministic state machine, cooldown, failsafes, extension ports
├── syncro-ipc        # Local Unix Domain Socket JSON-line IPC contract
├── syncro-daemon     # Background daemon binary (`syncrod`) with tray, edge & clipboard
└── syncro-gui        # Unprivileged GPUI Kit desktop application (`syncro-gui`)
```

`syncrod` and `syncro-gui` run as **separate processes**: closing the GUI window leaves `syncrod` and its system tray icon active in the background.

## Requirements

- Linux kernel with `evdev` and `uinput` support.
- Optional clipboard helpers: `wl-clipboard` (Wayland) or `xclip`/`xsel` (X11).
- Rust **1.100+** (edition 2024) only if building from source (required by `gpui-kit 0.13.0`).

## Installation

### Option 1: Install from the latest GitHub Release (recommended)

Download the prebuilt **distro-agnostic** `x86_64` Linux archive (`syncroinput-v*-x86_64-linux.tar.gz`) and its `.sha256` checksum from the **[Latest Release](https://github.com/MarkOne-dev/SyncroInput/releases/latest)** (works on Arch/CachyOS, Ubuntu/Debian, Fedora, openSUSE, and other `systemd`-based Linux distros):

```bash
sha256sum -c syncroinput-v*-x86_64-linux.tar.gz.sha256
tar -xzf syncroinput-v*-x86_64-linux.tar.gz
cd syncroinput-v*-x86_64-linux
./packaging/install.sh --skip-build
```

### Option 2: Build and install from source

```bash
./packaging/install.sh
```

The installer sets up:
- Binaries in `/usr/local/bin/` (`syncrod`, `syncro-gui`)
- `udev` rule in `/etc/udev/rules.d/99-syncroinput.rules` (and reloads `udev`)
- Membership in the `input` group (prompts to reboot **only** if newly added)
- `systemd` user unit in `/usr/lib/systemd/user/syncroinput.service` (started on demand when opening `syncro-gui`, and restarted on upgrades if running)
- Scalable SVG icon and freedesktop `.desktop` launcher
- Optional opt-in LAN-only firewall rules for **UFW** or **firewalld**

## Uninstallation

Remove binaries, systemd service, udev rule, icon, desktop entry, and firewall profiles (preserves `~/.config/syncroinput` by default):

```bash
./packaging/uninstall.sh
```

To also delete your local configuration, identity keys, and trusted peers (`~/.config/syncroinput`):

```bash
./packaging/uninstall.sh --purge-config
```

## Quick Start

1. Open **SyncroInput** on both Linux machines connected to the same local network.
2. Give each machine a unique **Node Name** under **Network & Security**.
3. On **Overview** (or **Peers**), click **Pair** next to the remote machine on the **Nearby Devices Radar**.
4. Verify that the **6-digit SAS code** matches on both screens and click **Confirm & Pair**.
5. On the **Screen Layout & Control Owner** card, choose which side the remote screen sits on and click **Make this PC Primary** on the machine whose keyboard and mouse you want to use — the other machine mirrors the layout automatically.
6. Switch control by moving the cursor to the configured screen edge or pressing **`Ctrl+Alt+S`**.
7. Emergency release at any time with **`Ctrl+Alt+Shift+Escape`** (or **Release Control** from the header/tray).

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
