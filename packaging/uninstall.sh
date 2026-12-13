#!/usr/bin/env bash
set -euo pipefail

# Distro-agnostic uninstaller for SyncroInput.
# Removes installed binaries, systemd user service, udev rule, desktop entry,
# icon, and firewall profiles. User configuration (~/.config/syncroinput) is
# preserved unless --purge-config is passed.

PURGE_CONFIG=false
TARGET_USER="${SUDO_USER:-${USER:-}}"

for arg in "$@"; do
  case "${arg}" in
    --purge-config)
      PURGE_CONFIG=true
      ;;
    -h|--help)
      cat <<'EOF'
Usage: ./packaging/uninstall.sh [--purge-config]

Options:
  --purge-config   Also remove ~/.config/syncroinput (keys, known_peers, config.toml)
  -h, --help       Show this help message
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: ${arg}" >&2
      exit 1
      ;;
  esac
done

echo "Stopping and disabling syncroinput.service..."
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user disable --now syncroinput.service >/dev/null 2>&1 || true
fi
pkill -x syncrod >/dev/null 2>&1 || true
pkill -x syncro-gui >/dev/null 2>&1 || true

echo "Removing binaries from /usr/local/bin..."
sudo rm -f /usr/local/bin/syncrod /usr/local/bin/syncro-gui

echo "Removing systemd user service unit..."
sudo rm -f /usr/lib/systemd/user/syncroinput.service
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload >/dev/null 2>&1 || true
fi

echo "Removing udev rule..."
sudo rm -f /etc/udev/rules.d/99-syncroinput.rules
if command -v udevadm >/dev/null 2>&1; then
  sudo udevadm control --reload-rules >/dev/null 2>&1 || true
  sudo udevadm trigger >/dev/null 2>&1 || true
fi

echo "Removing application icon and desktop launcher..."
sudo rm -f /usr/share/icons/hicolor/scalable/apps/syncroinput.svg
sudo rm -f /usr/share/applications/syncroinput.desktop
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  sudo gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  sudo update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi

echo "Removing firewall profiles..."
if command -v ufw >/dev/null 2>&1 && sudo ufw status 2>/dev/null | grep -q "Status: active"; then
  read -r -p "Detected active UFW firewall. Remove SyncroInput LAN rules too? [y/N] " reply
  if [[ "${reply}" =~ ^[Yy]$ ]]; then
    for subnet in 192.168.0.0/16 10.0.0.0/8 172.16.0.0/12; do
      sudo ufw delete allow from "${subnet}" to any app SyncroInput >/dev/null 2>&1 || true
    done
    sudo ufw delete allow to 239.255.77.77 port 24802 proto udp >/dev/null 2>&1 || true
    sudo ufw reload >/dev/null 2>&1 || true
  fi
fi
sudo rm -f /etc/ufw/applications.d/syncroinput

if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  read -r -p "Detected active firewalld. Remove SyncroInput service from the default zone? [y/N] " reply
  if [[ "${reply}" =~ ^[Yy]$ ]]; then
    sudo firewall-cmd --permanent --remove-service=syncroinput >/dev/null 2>&1 || true
    sudo firewall-cmd --reload >/dev/null 2>&1 || true
  fi
fi
sudo rm -f /usr/lib/firewalld/services/syncroinput.xml

# Clean up stale runtime IPC socket if present.
if [[ -n "${XDG_RUNTIME_DIR:-}" ]]; then
  rm -f "${XDG_RUNTIME_DIR}/syncroinput.sock"
fi

if [[ "${PURGE_CONFIG}" == true ]]; then
  if [[ -n "${TARGET_USER}" && "${TARGET_USER}" != "root" ]]; then
    TARGET_HOME="$(getent passwd "${TARGET_USER}" | cut -d: -f6)"
    if [[ -n "${TARGET_HOME}" ]]; then
      echo "Removing configuration directory ${TARGET_HOME}/.config/syncroinput..."
      rm -rf "${TARGET_HOME}/.config/syncroinput"
    fi
  fi
else
  echo "Preserved user configuration in ~/.config/syncroinput (use --purge-config to remove it)."
fi

echo ""
echo "SyncroInput uninstall complete!"
echo "Note: Your user was kept in the 'input' group (remove manually with 'sudo gpasswd -d <user> input' if desired)."
