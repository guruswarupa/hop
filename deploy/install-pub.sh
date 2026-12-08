#!/usr/bin/env bash
# Install hop-pub as a systemd service. Run from the unpacked release folder:
#   sudo ./install-pub.sh "Our pub"
#   sudo ./install-pub.sh "Hop" --identity /path/to/identity.key   # reuse an existing pub identity
set -euo pipefail
NAME="${1:-Hop pub}"
IDENTITY=""
if [ "${2:-}" = "--identity" ]; then IDENTITY="${3:?--identity needs a file}"; fi
[ "$(id -u)" -eq 0 ] || { echo "Run with sudo: sudo ./install-pub.sh \"$NAME\""; exit 1; }
cd "$(dirname "$0")"
install -m 0755 hop-pub /usr/local/bin/hop-pub
install -m 0755 hop /usr/local/bin/hop
id hop >/dev/null 2>&1 || useradd --system --home /var/lib/hop-pub --shell /usr/sbin/nologin hop
install -d -o hop -g hop -m 0700 /var/lib/hop-pub
if [ -n "$IDENTITY" ]; then
  systemctl stop hop-pub 2>/dev/null || true
  install -o hop -g hop -m 0600 "$IDENTITY" /var/lib/hop-pub/identity.key
  echo "Using the supplied pub identity."
fi
printf 'HOP_PUB_NAME=%s\nHOP_PUB_LISTEN=0.0.0.0:7777\nRUST_LOG=info,iroh=warn,noq=warn\n' "$NAME" > /etc/hop-pub.env
install -m 0644 hop-pub.service /etc/systemd/system/hop-pub.service
systemctl daemon-reload
systemctl enable --now hop-pub
echo "Waiting for the pub to start..."
for _ in $(seq 1 30); do
  CODE="$(journalctl -u hop-pub --no-pager -o cat 2>/dev/null | grep -o 'hop1\.[a-z0-9]*' | tail -1 || true)"
  [ -n "$CODE" ] && break
  sleep 1
done
echo
if [ -n "${CODE:-}" ]; then
  echo "Pub is running. Its invite code:"
  echo
  echo "  $CODE"
  echo
  echo "In Hop on each phone: Settings → Pubs → Add, and paste the code."
else
  echo "Pub is starting. Get the invite code with:  journalctl -u hop-pub | grep hop1."
fi
