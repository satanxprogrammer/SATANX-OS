#!/usr/bin/env bash
set -euo pipefail

REPO="satanxprogrammer/SATANX-OS"
BOOT_RUN_ID="${SATANX_BOOT_RUN_ID:-}"
ARTIFACT_NAME="satanx-os-boot-and-debug-evidence"
ISO="${1:-$PWD/satanx-os.iso}"
HTTP_PORT="${SATANX_NOVNC_PORT:-6080}"
VNC_DISPLAY="${SATANX_VNC_DISPLAY:-1}"
VNC_PORT=$((5900 + VNC_DISPLAY))
NOVNC_WEB_DIR="${NOVNC_WEB_DIR:-}"

if [[ $# -eq 0 || ! -f "$ISO" ]]; then
  if ! command -v gh >/dev/null 2>&1; then
    echo "ISO not found and GitHub CLI (gh) is unavailable." >&2
    echo "Download satanx-os.iso from the SATANX-OS Actions artifact and retry." >&2
    exit 1
  fi
  if [[ -z "$BOOT_RUN_ID" ]]; then
    BOOT_RUN_ID="$(gh run list --repo "$REPO" --workflow kernel.yml --branch main --status success --limit 1 --json databaseId --jq '.[0].databaseId')"
  fi
  if [[ -z "$BOOT_RUN_ID" || "$BOOT_RUN_ID" == "null" ]]; then
    echo "Could not find a successful kernel-build run on main." >&2
    echo "Set SATANX_BOOT_RUN_ID to a successful run ID and retry." >&2
    exit 1
  fi
  echo "Downloading the latest successful SATANX-OS boot artifact from run $BOOT_RUN_ID..."
  # gh extracts every artifact file. Use a fresh directory so files left by an
  # earlier run (for example satanx-uefi.img) cannot collide with extraction.
  DOWNLOAD_DIR="$(mktemp -d "${TMPDIR:-/tmp}/satanx-boot-artifact.XXXXXX")"
  if ! gh run download "$BOOT_RUN_ID" --repo "$REPO" --name "$ARTIFACT_NAME" --dir "$DOWNLOAD_DIR"; then
    rm -rf "$DOWNLOAD_DIR"
    exit 1
  fi
  if [[ ! -f "$DOWNLOAD_DIR/satanx-os.iso" ]]; then
    echo "Artifact did not contain satanx-os.iso." >&2
    rm -rf "$DOWNLOAD_DIR"
    exit 1
  fi
  cp "$DOWNLOAD_DIR/satanx-os.iso" ./satanx-os.iso
  rm -rf "$DOWNLOAD_DIR"
  ISO="$PWD/satanx-os.iso"
fi

if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
  echo "QEMU is missing. Install it with:" >&2
  echo "sudo apt-get update && sudo apt-get install -y qemu-system-x86" >&2
  exit 1
fi
if ! command -v websockify >/dev/null 2>&1; then
  echo "websockify is missing. Install it with:" >&2
  echo "sudo apt-get update && sudo apt-get install -y novnc websockify" >&2
  exit 1
fi
if [[ -z "$NOVNC_WEB_DIR" ]]; then
  for candidate in /usr/share/novnc /usr/share/noVNC; do
    if [[ -f "$candidate/vnc.html" ]]; then
      NOVNC_WEB_DIR="$candidate"
      break
    fi
  done
fi
if [[ -z "$NOVNC_WEB_DIR" || ! -f "$NOVNC_WEB_DIR/vnc.html" ]]; then
  echo "Could not locate noVNC's vnc.html. Set NOVNC_WEB_DIR to its web directory." >&2
  exit 1
fi
if command -v file >/dev/null 2>&1; then
  file "$ISO" | grep -qi 'ISO 9660' || {
    echo "The supplied file does not look like an ISO-9660 image: $ISO" >&2
    exit 1
  }
fi

echo "ISO: $ISO"
echo "VM: QEMU / x86-64 / 512 MiB RAM / 1 vCPU / TCG"
echo "VNC: 127.0.0.1:$VNC_PORT (proxied through noVNC on port $HTTP_PORT)"
echo
echo "In the Codespaces Ports tab, forward port $HTTP_PORT and keep it Private."
echo "Then open: https://<your-codespace>-$HTTP_PORT.app.github.dev/vnc.html?autoconnect=true&resize=scale&path=websockify"
echo
echo "The terminal below is the VM's COM1 serial console. Type shell commands here."
echo "Press Ctrl+C here to stop the VM."
echo

websockify --web="$NOVNC_WEB_DIR" "0.0.0.0:$HTTP_PORT" "127.0.0.1:$VNC_PORT" \
  > /tmp/satanx-novnc.log 2>&1 &
NOVNC_PID=$!
cleanup() {
  kill "$NOVNC_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

sleep 1
if ! kill -0 "$NOVNC_PID" 2>/dev/null; then
  echo "noVNC/websockify failed to start. Log:" >&2
  cat /tmp/satanx-novnc.log >&2 || true
  exit 1
fi

qemu-system-x86_64 \
  -machine q35,accel=tcg \
  -cpu max \
  -m 512M \
  -smp 1 \
  -vga std \
  -cdrom "$ISO" \
  -boot order=d \
  -display none \
  -vnc "127.0.0.1:$VNC_DISPLAY" \
  -serial stdio \
  -monitor none \
  -no-reboot \
  -no-shutdown
