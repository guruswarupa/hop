#!/bin/sh
# Installs (or updates) a Hop pub as a background service on Linux or macOS.
#
#   curl -fsSL https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.sh | sh
#
# Options (after `sh -s --` when piped, e.g. `... | sh -s -- --uninstall`):
#   --name NAME        the pub's display name (or HOP_PUB_NAME); kept on update
#   --version X.Y.Z    install that release instead of the latest (or HOP_VERSION)
#   --identity FILE    run the pub with an existing identity.key
#   --from DIR         install from an unpacked release folder, no download
#   --uninstall        stop and remove the service and binaries (data is kept)
#   --purge            with --uninstall, also delete the data and identity
#
# Environment:
#   HOP_PUB_ARGS       extra hop-pub flags, e.g. "--invite-only" (kept on update)
#   HOP_RELEASE_BASE   release API base (default https://api.github.com/repos/nareshkarthigeyan/hop);
#                      the script reads $HOP_RELEASE_BASE/releases/latest
#
# Linux: systemd service `hop-pub` running as user `hop`, data in
# /var/lib/hop-pub, logs in the journal. Without systemd it installs the
# binaries and prints how to start the pub. macOS: LaunchDaemon
# social.hop.pub running as you, data in /usr/local/var/hop-pub, logs in
# /usr/local/var/log/hop-pub.log. Re-running the script updates in place.
set -eu
umask 022

REPO="nareshkarthigeyan/hop"
API="${HOP_RELEASE_BASE:-https://api.github.com/repos/$REPO}"
API="${API%/}"
ONE_LINER="curl -fsSL https://raw.githubusercontent.com/$REPO/main/scripts/install-pub.sh | sh"
LABEL="social.hop.pub"
BIN_DIR="/usr/local/bin"

say() { printf '%s\n' "$*"; }
warn() { printf 'install-pub: %s\n' "$*" >&2; }
die() { warn "$*"; exit 1; }

usage() { sed -n '2,25p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//' || true; }

NAME="${HOP_PUB_NAME:-}"
VERSION="${HOP_VERSION:-}"
if [ -n "${HOP_PUB_ARGS+x}" ]; then ARGS_SET=1; else ARGS_SET=0; fi
EXTRA_ARGS="${HOP_PUB_ARGS:-}"
IDENTITY=""
FROM=""
ACTION="install"
PURGE=0

while [ $# -gt 0 ]; do
  case "$1" in
    --name) [ $# -ge 2 ] || die "--name needs a value"; NAME="$2"; shift 2 ;;
    --name=*) NAME="${1#*=}"; shift ;;
    --version) [ $# -ge 2 ] || die "--version needs a value"; VERSION="$2"; shift 2 ;;
    --version=*) VERSION="${1#*=}"; shift ;;
    --identity) [ $# -ge 2 ] || die "--identity needs a file"; IDENTITY="$2"; shift 2 ;;
    --identity=*) IDENTITY="${1#*=}"; shift ;;
    --from) [ $# -ge 2 ] || die "--from needs a folder"; FROM="$2"; shift 2 ;;
    --from=*) FROM="${1#*=}"; shift ;;
    --uninstall) ACTION="uninstall"; shift ;;
    --purge) PURGE=1; shift ;;
    -h|--help) usage; exit 0 ;;
    -*) die "unknown option: $1 (try --help)" ;;
    *) NAME="$1"; shift ;; # old style: install-pub.sh "Our pub"
  esac
done
VERSION="${VERSION#v}"

# Run from an unpacked release folder (./install-pub.sh): use the binaries
# next to the script instead of downloading.
case "$0" in
  */install-pub.sh|install-pub.sh)
    SELF_DIR="$(cd "$(dirname "$0")" && pwd)"
    if [ -z "$FROM" ] && [ -z "$VERSION" ] && [ -f "$SELF_DIR/hop-pub" ] && [ -f "$SELF_DIR/hop" ]; then
      FROM="$SELF_DIR"
    fi ;;
esac

# ---------------------------------------------------------------- platform
case "$(uname -s)" in
  Linux) OS=linux ;;
  Darwin) OS=macos ;;
  MINGW*|MSYS*|CYGWIN*) die "on Windows use install-pub.ps1 (see docs/RUN_A_PUB.md)" ;;
  *) die "unsupported OS: $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64|amd64) ARCH=x86_64 ;;
  aarch64|arm64) ARCH=arm64 ;;
  armv7*|armv8l) ARCH=armv7 ;;
  armv6*|armv5*) die "this ARM CPU ($(uname -m), e.g. Pi Zero / Pi 1) isn't supported; use a Pi 2 or newer" ;;
  *) die "unsupported CPU: $(uname -m)" ;;
esac
# An Intel shell under Rosetta on Apple silicon: use the native build.
if [ "$OS" = macos ] && [ "$ARCH" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
  ARCH=arm64
fi
[ "$OS-$ARCH" != macos-armv7 ] || die "unsupported platform"
PLATFORM="$OS-$ARCH"

if [ "$OS" = linux ]; then
  DATA="/var/lib/hop-pub"
  ENV_FILE="/etc/hop-pub.env"
  UNIT="/etc/systemd/system/hop-pub.service"
  RUN_USER="hop"
else
  DATA="/usr/local/var/hop-pub"
  LOG_DIR="/usr/local/var/log"
  LOG_FILE="$LOG_DIR/hop-pub.log"
  PLIST="/Library/LaunchDaemons/$LABEL.plist"
fi

if [ "$(id -u)" -eq 0 ]; then
  SUDO=""
else
  command -v sudo >/dev/null 2>&1 || die "run this as root (sudo isn't installed)"
  SUDO="sudo"
  say "Some steps need administrator rights; sudo may ask for your password."
fi
if [ "$OS" = macos ]; then
  if [ "$(id -u)" -eq 0 ]; then RUN_USER="${SUDO_USER:-root}"; else RUN_USER="$(id -un)"; fi
fi

HAS_SYSTEMD=0
if [ "$OS" = linux ] && [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
  HAS_SYSTEMD=1
fi

TMP="$(mktemp -d 2>/dev/null || mktemp -d -t hop-pub)"
trap 'rm -rf "$TMP"' EXIT
trap 'exit 130' INT TERM

# ------------------------------------------------------------------ helpers
fetch() { # URL DEST
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 2 -A "hop-pub-installer" -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -U "hop-pub-installer" -O "$2" "$1"
  else
    die "need curl or wget"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | cut -d' ' -f1
  elif command -v openssl >/dev/null 2>&1; then openssl dgst -sha256 -r "$1" | cut -d' ' -f1
  else die "need sha256sum, shasum or openssl to check the download"
  fi
}

# Escapes for a double-quoted systemd EnvironmentFile / sh value.
env_quote() { printf '"%s"' "$(printf '%s' "$1" | sed 's/[\\"$`]/\\&/g')"; }
xml_escape() { printf '%s' "$1" | sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g'; }

service_stop() {
  if [ "$OS" = macos ]; then
    if $SUDO launchctl print "system/$LABEL" >/dev/null 2>&1; then
      $SUDO launchctl bootout "system/$LABEL" 2>/dev/null || true
      i=0
      while $SUDO launchctl print "system/$LABEL" >/dev/null 2>&1 && [ $i -lt 20 ]; do sleep 0.5; i=$((i + 1)); done
    fi
  elif [ "$HAS_SYSTEMD" = 1 ]; then
    $SUDO systemctl stop hop-pub 2>/dev/null || true
  fi
}

# Copies a binary next to its destination and renames it into place, so a
# running pub's executable is never overwritten mid-update.
put_bin() { # SRC NAME
  $SUDO mkdir -p "$BIN_DIR"
  $SUDO cp "$1" "$BIN_DIR/.$2.new"
  $SUDO chmod 0755 "$BIN_DIR/.$2.new"
  $SUDO mv -f "$BIN_DIR/.$2.new" "$BIN_DIR/$2"
}

# ---------------------------------------------------------------- uninstall
if [ "$ACTION" = uninstall ]; then
  say "Removing the Hop pub..."
  service_stop
  if [ "$OS" = macos ]; then
    $SUDO rm -f "$PLIST"
    [ "$PURGE" = 1 ] && $SUDO rm -f "$LOG_FILE"
  else
    if [ "$HAS_SYSTEMD" = 1 ]; then
      $SUDO systemctl disable hop-pub >/dev/null 2>&1 || true
      $SUDO rm -f "$UNIT"
      $SUDO systemctl daemon-reload
    elif command -v pgrep >/dev/null 2>&1 && pgrep -x hop-pub >/dev/null 2>&1; then
      warn "a hop-pub process is still running; stop it with: sudo pkill -x hop-pub"
    fi
    $SUDO rm -f "$ENV_FILE"
  fi
  $SUDO rm -f "$BIN_DIR/hop-pub" "$BIN_DIR/hop"
  if [ "$PURGE" = 1 ]; then
    $SUDO rm -rf "$DATA"
    if [ "$OS" = linux ] && id hop >/dev/null 2>&1; then
      if command -v userdel >/dev/null 2>&1; then $SUDO userdel hop 2>/dev/null || true
      elif command -v deluser >/dev/null 2>&1; then $SUDO deluser hop 2>/dev/null || true
      fi
    fi
    say "Removed the pub, its data and its identity."
    for d in "$DATA".replaced-*; do
      [ -d "$d" ] && say "Older data set aside by --identity is still in $d (sudo rm -rf it if unneeded)."
    done
  else
    say "Removed the pub service and binaries."
    if $SUDO test -d "$DATA"; then
      say "Its data and identity are kept in $DATA (back up identity.key if you may"
      say "bring this pub back). To delete them too: sudo rm -rf $DATA"
    fi
  fi
  exit 0
fi

# ----------------------------------------------------------------- download
if [ -n "$IDENTITY" ]; then
  [ -f "$IDENTITY" ] || die "--identity: no such file: $IDENTITY"
  IDENTITY="$(cd "$(dirname "$IDENTITY")" && pwd)/$(basename "$IDENTITY")"
fi

if [ -n "$FROM" ]; then
  SRC="$(cd "$FROM" && pwd)"
  [ -f "$SRC/hop-pub" ] && [ -f "$SRC/hop" ] || die "$SRC has no hop-pub and hop binaries"
  REL_VERSION="$(basename "$SRC" | sed -n "s/^hop-pub-\(.*\)-$PLATFORM\$/\1/p")"
  say "Installing from $SRC"
else
  if [ -n "$VERSION" ]; then REL_URL="$API/releases/tags/v$VERSION"; else REL_URL="$API/releases/latest"; fi
  ASSET_URL=""
  SUMS_URL=""
  if fetch "$REL_URL" "$TMP/release.json" 2>/dev/null; then
    # One JSON member per line, without needing jq.
    # shellcheck disable=SC2020
    tr ',{}[' '\n\n\n\n' < "$TMP/release.json" \
      | sed -n 's/^[[:space:]]*"browser_download_url"[[:space:]]*:[[:space:]]*"\([^"]*\)".*$/\1/p' > "$TMP/urls"
    ASSET_URL="$(grep "/hop-pub-[^/]*-$PLATFORM\.tar\.gz\$" "$TMP/urls" | head -n 1 || true)"
    SUMS_URL="$(grep '/SHA256SUMS$' "$TMP/urls" | head -n 1 || true)"
  elif [ -z "${HOP_RELEASE_BASE:-}" ]; then
    # API unreachable or rate limited: GitHub's download redirects need no API.
    if [ -n "$VERSION" ]; then DL="https://github.com/$REPO/releases/download/v$VERSION"
    else DL="https://github.com/$REPO/releases/latest/download"; fi
    SUMS_URL="$DL/SHA256SUMS"
  else
    die "couldn't read $REL_URL"
  fi
  [ -n "$SUMS_URL" ] || die "the release at $REL_URL has no SHA256SUMS, so the download can't be checked"
  fetch "$SUMS_URL" "$TMP/SHA256SUMS" || die "couldn't download $SUMS_URL"
  if [ -z "$ASSET_URL" ] && [ -n "${DL:-}" ]; then
    A="$(awk '{n=$2; sub(/^\*/,"",n); print n}' "$TMP/SHA256SUMS" | grep "^hop-pub-.*-$PLATFORM\.tar\.gz\$" | head -n 1 || true)"
    [ -n "$A" ] && ASSET_URL="$DL/$A"
  fi
  [ -n "$ASSET_URL" ] || die "the ${VERSION:-latest} release has no hop-pub build for $PLATFORM"
  ASSET="${ASSET_URL##*/}"
  REL_VERSION="$(printf '%s' "$ASSET" | sed "s/^hop-pub-\(.*\)-$PLATFORM\.tar\.gz\$/\1/")"
  say "Downloading $ASSET..."
  fetch "$ASSET_URL" "$TMP/$ASSET" || die "couldn't download $ASSET_URL"
  WANT="$(awk -v f="$ASSET" '{n=$2; sub(/^\*/,"",n); sub(/.*\//,"",n); if (n == f) { print tolower($1); exit }}' "$TMP/SHA256SUMS")"
  [ -n "$WANT" ] || die "SHA256SUMS doesn't list $ASSET"
  GOT="$(sha256 "$TMP/$ASSET")"
  [ "$WANT" = "$GOT" ] || die "checksum mismatch for $ASSET (expected $WANT, got $GOT); not installing"
  say "Checksum OK ($GOT)"
  mkdir "$TMP/x"
  tar -xzf "$TMP/$ASSET" -C "$TMP/x"
  SRC="$(find "$TMP/x" -type f -name hop-pub | head -n 1)"
  [ -n "$SRC" ] || die "$ASSET has no hop-pub binary"
  SRC="$(dirname "$SRC")"
fi

# ------------------------------------------------------- settings (kept on update)
if [ "$OS" = linux ] && [ -f "$ENV_FILE" ]; then
  if [ -z "$NAME" ]; then
    NAME="$(sed -n 's/^HOP_PUB_NAME=//p' "$ENV_FILE" | tail -n 1 | sed 's/^"\(.*\)"$/\1/; s/\\\(.\)/\1/g')"
  fi
  if [ "$ARGS_SET" = 0 ]; then
    EXTRA_ARGS="$(sed -n 's/^HOP_PUB_ARGS=//p' "$ENV_FILE" | tail -n 1 | sed 's/^"\(.*\)"$/\1/; s/\\\(.\)/\1/g')"
  fi
elif [ "$OS" = macos ] && [ -f "$PLIST" ]; then
  PB=/usr/libexec/PlistBuddy
  [ -n "$NAME" ] || NAME="$($PB -c 'Print :EnvironmentVariables:HOP_PUB_NAME' "$PLIST" 2>/dev/null || true)"
  [ "$ARGS_SET" = 1 ] || EXTRA_ARGS="$($PB -c 'Print :EnvironmentVariables:HOP_PUB_ARGS' "$PLIST" 2>/dev/null || true)"
fi
[ -n "$NAME" ] || NAME="Hop pub"

# ------------------------------------------------------------------ install
if $SUDO test -f "$DATA/identity.key"; then FRESH=0; else FRESH=1; fi
service_stop

put_bin "$SRC/hop-pub" hop-pub
put_bin "$SRC/hop" hop

if [ "$OS" = linux ] && ! id hop >/dev/null 2>&1; then
  NOLOGIN="$(command -v nologin 2>/dev/null || echo /usr/sbin/nologin)"
  if command -v useradd >/dev/null 2>&1; then
    $SUDO useradd --system --user-group --home-dir "$DATA" --no-create-home --shell "$NOLOGIN" hop
  elif command -v adduser >/dev/null 2>&1; then # BusyBox (Alpine)
    $SUDO addgroup -S hop 2>/dev/null || true
    $SUDO adduser -S -D -H -h "$DATA" -s "$NOLOGIN" -G hop hop
  else
    die "can't create the hop user (no useradd or adduser)"
  fi
fi
RUN_GROUP="$(id -gn "$RUN_USER")"
$SUDO mkdir -p "$DATA"
$SUDO chown "$RUN_USER:$RUN_GROUP" "$DATA"
$SUDO chmod 0700 "$DATA"

if [ -n "$IDENTITY" ]; then
  say
  say "NOTICE: this pub will use the identity in $IDENTITY."
  say "  An identity must run on ONE machine at a time. Stop the pub everywhere"
  say "  else that uses this identity.key before this one starts, or the two will"
  say "  fight over members' connections."
  say
  if $SUDO test -f "$DATA/identity.key" && ! $SUDO cmp -s "$IDENTITY" "$DATA/identity.key"; then
    OLD="$DATA.replaced-$(date +%Y%m%d%H%M%S)"
    $SUDO mv "$DATA" "$OLD"
    $SUDO mkdir -p "$DATA"
    $SUDO chown "$RUN_USER:$RUN_GROUP" "$DATA"
    $SUDO chmod 0700 "$DATA"
    say "The previous identity and data were moved to $OLD"
  fi
  $SUDO cp "$IDENTITY" "$DATA/identity.key"
  $SUDO chown "$RUN_USER:$RUN_GROUP" "$DATA/identity.key"
  $SUDO chmod 0600 "$DATA/identity.key"
  FRESH=0
fi

START_TS="$(date '+%Y-%m-%d %H:%M:%S')"
STARTED=0

if [ "$OS" = linux ]; then
  {
    printf '# Settings for the hop-pub service; restart it after editing.\n'
    printf 'HOP_PUB_NAME=%s\n' "$(env_quote "$NAME")"
    printf '# Extra hop-pub flags, e.g. --invite-only or --no-default-pubs\n'
    printf 'HOP_PUB_ARGS=%s\n' "$(env_quote "$EXTRA_ARGS")"
  } > "$TMP/hop-pub.env"
  $SUDO cp "$TMP/hop-pub.env" "$ENV_FILE"
  $SUDO chmod 0644 "$ENV_FILE"

  if [ "$HAS_SYSTEMD" = 1 ]; then
    cat > "$TMP/hop-pub.service" <<'EOF'
[Unit]
Description=Hop pub (always-on Hop node)
Documentation=https://github.com/nareshkarthigeyan/hop/blob/main/docs/RUN_A_PUB.md
After=network-online.target
Wants=network-online.target

[Service]
User=hop
Group=hop
Environment=HOP_PUB_LISTEN=0.0.0.0:7777
Environment=RUST_LOG=info,iroh=warn,noq=warn
Environment=NO_COLOR=1
EnvironmentFile=-/etc/hop-pub.env
ExecStart=/usr/local/bin/hop-pub --data-dir /var/lib/hop-pub $HOP_PUB_ARGS
Restart=always
RestartSec=5
StateDirectory=hop-pub
StateDirectoryMode=0700
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ReadWritePaths=/var/lib/hop-pub
MemoryMax=512M

[Install]
WantedBy=multi-user.target
EOF
    $SUDO cp "$TMP/hop-pub.service" "$UNIT"
    $SUDO chmod 0644 "$UNIT"
    $SUDO systemctl daemon-reload
    $SUDO systemctl enable hop-pub >/dev/null 2>&1
    $SUDO systemctl restart hop-pub
    STARTED=1
  fi
else
  $SUDO mkdir -p "$LOG_DIR"
  $SUDO touch "$LOG_FILE"
  $SUDO chown "$RUN_USER:$RUN_GROUP" "$LOG_FILE"
  {
    cat <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>$BIN_DIR/hop-pub</string>
    <string>--data-dir</string>
    <string>$DATA</string>
EOF
    # HOP_PUB_ARGS is split on spaces, like a shell would.
    for a in $EXTRA_ARGS; do printf '    <string>%s</string>\n' "$(xml_escape "$a")"; done
    cat <<EOF
  </array>
  <key>UserName</key><string>$(xml_escape "$RUN_USER")</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>HOP_PUB_NAME</key><string>$(xml_escape "$NAME")</string>
    <key>HOP_PUB_ARGS</key><string>$(xml_escape "$EXTRA_ARGS")</string>
    <key>HOP_PUB_LISTEN</key><string>0.0.0.0:7777</string>
    <key>RUST_LOG</key><string>info,iroh=warn,noq=warn</string>
    <key>NO_COLOR</key><string>1</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>5</integer>
  <key>ProcessType</key><string>Background</string>
  <key>StandardOutPath</key><string>$LOG_FILE</string>
  <key>StandardErrorPath</key><string>$LOG_FILE</string>
</dict>
</plist>
EOF
  } > "$TMP/$LABEL.plist"
  plutil -lint "$TMP/$LABEL.plist" >/dev/null || die "generated an invalid launchd plist"
  LOG_LINES="$($SUDO wc -l < "$LOG_FILE" | tr -d ' ')"
  $SUDO cp "$TMP/$LABEL.plist" "$PLIST"
  $SUDO chown root:wheel "$PLIST"
  $SUDO chmod 0644 "$PLIST"
  $SUDO launchctl bootstrap system "$PLIST"
  STARTED=1
fi

# ------------------------------------------------------------------- report
recent_logs() {
  if [ "$OS" = macos ]; then
    $SUDO tail -n "+$((LOG_LINES + 1))" "$LOG_FILE" 2>/dev/null || true
  else
    $SUDO journalctl -u hop-pub --since "$START_TS" --no-pager -o cat 2>/dev/null || true
  fi
}

CODE=""
if [ "$STARTED" = 1 ]; then
  say "Starting the pub..."
  i=0
  while [ $i -lt 45 ]; do
    CODE="$(recent_logs | grep -o 'hop1\.[A-Za-z0-9]*' | tail -n 1 || true)"
    [ -n "$CODE" ] && break
    sleep 1
    i=$((i + 1))
  done
fi

say
say "Hop pub ${REL_VERSION:+$REL_VERSION }installed for $PLATFORM."
say "  name:      $NAME${EXTRA_ARGS:+  (flags: $EXTRA_ARGS)}"
say "  binaries:  $BIN_DIR/hop-pub, $BIN_DIR/hop"
say "  data:      $DATA"
if [ -n "$IDENTITY" ]; then
  say "  identity:  $DATA/identity.key (copied from $IDENTITY)"
elif [ "$FRESH" = 1 ]; then
  say "  identity:  $DATA/identity.key (new). Back it up: it IS the pub."
else
  say "  identity:  $DATA/identity.key (kept)"
fi

if [ "$OS" = macos ]; then
  STATE="$($SUDO launchctl print "system/$LABEL" 2>/dev/null | sed -n 's/^[[:space:]]*state = //p' | head -n 1)"
  say "  status:    ${STATE:-unknown}   (sudo launchctl print system/$LABEL)"
  say "  logs:      $LOG_FILE   (tail -f $LOG_FILE)"
  say "  restart:   sudo launchctl kickstart -k system/$LABEL"
elif [ "$HAS_SYSTEMD" = 1 ]; then
  STATE="$(systemctl is-active hop-pub 2>/dev/null || true)"
  say "  status:    ${STATE:-unknown}   (systemctl status hop-pub)"
  say "  logs:      journalctl -u hop-pub -f"
  say "  settings:  $ENV_FILE  (then: sudo systemctl restart hop-pub)"
fi
say "  update:    run the installer again:  $ONE_LINER"
say "  uninstall: $ONE_LINER -s -- --uninstall"

if [ "$STARTED" = 0 ]; then
  say
  say "This system has no systemd, so the pub was installed but not started."
  say "Start it in the background (as root):"
  say
  say "  su -s /bin/sh hop -c 'set -a; . $ENV_FILE; set +a; NO_COLOR=1 nohup $BIN_DIR/hop-pub --data-dir $DATA \$HOP_PUB_ARGS >> $DATA/hop-pub.log 2>&1 &'"
  say
  say "and add that line to /etc/rc.local (or your init system) to start it at boot."
  if command -v rc-update >/dev/null 2>&1; then
    say "With OpenRC, create /etc/init.d/hop-pub containing:"
    say
    say "  #!/sbin/openrc-run"
    say "  command=$BIN_DIR/hop-pub"
    say "  command_args=\"--data-dir $DATA\""
    say "  command_user=hop:hop"
    say "  supervisor=supervise-daemon"
    say "  output_log=$DATA/hop-pub.log; error_log=$DATA/hop-pub.log"
    say "  depend() { need net; }"
    say
    say "then: chmod +x /etc/init.d/hop-pub && rc-update add hop-pub && rc-service hop-pub start"
  fi
  say "Logs: $DATA/hop-pub.log   Invite code: grep -o 'hop1\\.[a-z0-9]*' $DATA/hop-pub.log | tail -n 1"
elif [ -n "$CODE" ]; then
  say
  say "The pub is running. Its invite code:"
  say
  say "  $CODE"
  say
  say "Phones with Hop find default pubs on their own; to add this one, open"
  say "Hop -> Settings -> Pubs -> Add and paste the code."
else
  say
  say "The pub is starting; it prints its invite code (hop1...) in the logs within a minute."
fi
say "Optional: allow inbound UDP 7777 (router / firewall / cloud security group) for direct connections."
