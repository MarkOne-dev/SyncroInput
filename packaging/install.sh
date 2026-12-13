#!/usr/bin/env bash
set -euo pipefail

# Distro-agnostic installer for SyncroInput (binaries, udev rule, group input,
# systemd user unit, SVG application icon, and freedesktop .desktop launcher).

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
TARGET_USER="${SUDO_USER:-${USER:-}}"
SKIP_BUILD=false

for arg in "$@"; do
  case "${arg}" in
    --skip-build)
      SKIP_BUILD=true
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./packaging/install.sh [--skip-build]

Options:
  --skip-build   Install prebuilt binaries from target/release/ without rebuilding
  -h, --help     Show this help message
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: ${arg}" >&2
      exit 1
      ;;
  esac
done

if [[ "${SKIP_BUILD}" == false ]]; then
  echo "Building SyncroInput release binaries..."
  (cd "${REPO_ROOT}" && cargo build --release -p syncro-daemon -p syncro-gui)
fi

SYNCROD_BIN="${REPO_ROOT}/target/release/syncrod"
GUI_BIN="${REPO_ROOT}/target/release/syncro-gui"

if [[ ! -x "${SYNCROD_BIN}" || ! -x "${GUI_BIN}" ]]; then
  echo "Error: release binaries not found in target/release/." >&2
  echo "Run without --skip-build first." >&2
  exit 1
fi

echo "Installing binaries to /usr/local/bin..."
sudo install -Dm755 "${SYNCROD_BIN}" /usr/local/bin/syncrod
sudo install -Dm755 "${GUI_BIN}" /usr/local/bin/syncro-gui

echo "Installing udev rule for /dev/uinput..."
sudo install -Dm644 "${SCRIPT_DIR}/udev/99-syncroinput.rules" /etc/udev/rules.d/99-syncroinput.rules
sudo udevadm control --reload-rules
sudo udevadm trigger

if [[ -n "${TARGET_USER}" && "${TARGET_USER}" != "root" ]]; then
  if ! getent group input >/dev/null 2>&1; then
    echo "Creating 'input' system group..."
    sudo groupadd --system input
  fi
  echo "Adding user '${TARGET_USER}' to the 'input' group..."
  sudo usermod -aG input "${TARGET_USER}"
fi

echo "Installing systemd user service unit..."
if [[ -n "${TARGET_USER}" && "${TARGET_USER}" != "root" ]]; then
  TARGET_HOME="$(getent passwd "${TARGET_USER}" | cut -d: -f6)"
  if [[ -n "${TARGET_HOME}" ]]; then
    install -d -m 700 "${TARGET_HOME}/.config/syncroinput"
    if [[ "$(id -u)" -eq 0 ]]; then
      chown "${TARGET_USER}:${TARGET_USER}" "${TARGET_HOME}/.config/syncroinput"
    fi
  fi
fi
sudo install -Dm644 "${SCRIPT_DIR}/systemd/syncroinput.service" /usr/lib/systemd/user/syncroinput.service

echo "Installing application icon and desktop launcher..."
sudo install -Dm644 "${SCRIPT_DIR}/assets/syncroinput.svg" /usr/share/icons/hicolor/scalable/apps/syncroinput.svg
sudo install -Dm644 "${SCRIPT_DIR}/desktop/syncroinput.desktop" /usr/share/applications/syncroinput.desktop

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  sudo gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  sudo update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi

cat <<'EOF'

SyncroInput installation complete!

Next steps:
  1. Log out and log back in (or reboot) so the 'input' group permission takes effect.
  2. Enable and start the background daemon:
       systemctl --user enable --now syncroinput.service
  3. Open "SyncroInput" from your application menu (or run `syncro-gui`).
EOF
