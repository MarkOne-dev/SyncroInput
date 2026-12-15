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

NEEDS_RELOGIN=false
if [[ -n "${TARGET_USER}" && "${TARGET_USER}" != "root" ]]; then
  if ! getent group input >/dev/null 2>&1; then
    echo "Creating 'input' system group..."
    sudo groupadd --system input
  fi
  if id -nG "${TARGET_USER}" 2>/dev/null | tr ' ' '\n' | grep -qx "input"; then
    echo "User '${TARGET_USER}' is already in the 'input' group."
  else
    echo "Adding user '${TARGET_USER}' to the 'input' group..."
    sudo usermod -aG input "${TARGET_USER}"
    NEEDS_RELOGIN=true
  fi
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

if [[ -d /etc/ufw/applications.d ]]; then
  echo "Installing UFW application profile..."
  sudo install -Dm644 "${SCRIPT_DIR}/firewall/syncroinput.ufw" /etc/ufw/applications.d/syncroinput
fi

if [[ -d /usr/lib/firewalld/services ]]; then
  echo "Installing firewalld service profile..."
  sudo install -Dm644 "${SCRIPT_DIR}/firewall/syncroinput.xml" /usr/lib/firewalld/services/syncroinput.xml
fi

# Offer explicit opt-in LAN-only firewall configuration when a firewall is active.
if command -v ufw >/dev/null 2>&1 && sudo ufw status 2>/dev/null | grep -q "Status: active"; then
  read -r -p "Detected active UFW firewall. Allow SyncroInput on private LAN ranges only? [y/N] " reply
  if [[ "${reply}" =~ ^[Yy]$ ]]; then
    for subnet in 192.168.0.0/16 10.0.0.0/8 172.16.0.0/12; do
      sudo ufw allow from "${subnet}" to any app SyncroInput >/dev/null
    done
    # Allow link-local IPv4 multicast beacons for LAN radar discovery.
    sudo ufw allow to 239.255.77.77 port 24802 proto udp >/dev/null
    sudo ufw reload >/dev/null
    echo "UFW rules added for SyncroInput (private LAN only)."
  fi
elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  read -r -p "Detected active firewalld. Allow SyncroInput service in the default zone? [y/N] " reply
  if [[ "${reply}" =~ ^[Yy]$ ]]; then
    sudo firewall-cmd --reload >/dev/null
    sudo firewall-cmd --permanent --add-service=syncroinput >/dev/null
    sudo firewall-cmd --reload >/dev/null
    echo "firewalld rule added for SyncroInput."
  fi
fi

echo "Reloading systemd user units..."
if command -v systemctl >/dev/null 2>&1 && [[ "$(id -u)" -ne 0 ]]; then
  systemctl --user daemon-reload >/dev/null 2>&1 || true
  # Keep syncrod on-demand (started automatically when launching syncro-gui),
  # and disable legacy boot autostart if an older version enabled it.
  systemctl --user disable syncroinput.service >/dev/null 2>&1 || true
  if [[ "${NEEDS_RELOGIN}" == false ]] && systemctl --user is-active --quiet syncroinput.service 2>/dev/null; then
    echo "Restarting running syncroinput.service..."
    systemctl --user restart syncroinput.service >/dev/null 2>&1 || true
  fi
fi

echo ""
echo "SyncroInput installation complete!"
echo ""

if [[ "${NEEDS_RELOGIN}" == true ]]; then
  echo "Note: '${TARGET_USER}' was just added to the 'input' group."
  echo "Log out and log back in (or reboot) so the permission takes effect."
  if [[ -t 0 ]]; then
    read -r -p "Reboot now to apply 'input' group permissions? [y/N] " reboot_reply
    if [[ "${reboot_reply}" =~ ^[Yy]$ ]]; then
      sudo reboot
    fi
  fi
else
  echo "Open \"SyncroInput\" from your application menu (or run \`syncro-gui\`);"
  echo "the background daemon starts automatically when the app opens."
fi
