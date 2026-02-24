#!/usr/bin/env bash
set -euo pipefail

# ============================================================
#  MultiServer — Sign a Certificate with the CA
#
#  Usage:
#    sign_cert.sh --ca-dir <dir> (--daemon | --server <id>) [options]
#
#  Required:
#    --ca-dir <dir>           Directory containing ca.key and ca.crt
#    --daemon                 Generate the daemon server certificate
#    --server <id>            Generate a client certificate for game server <id>
#
#  Options:
#    --out <dir>              Output directory (default: same as --ca-dir)
#    --daemon-config <file>   Daemon cert config (default: <script_dir>/daemon.conf)
#    --client-config <file>   Client cert config (default: <script_dir>/client.conf)
#    --deploy <dir>           Copy client certs into <dir>/garrysmod/
#    --force                  Regenerate cert even if it already exists
#    -h, --help               Show this help
#
#  Examples:
#    sign_cert.sh --ca-dir ./daemon/certs --daemon
#    sign_cert.sh --ca-dir ./daemon/certs --server build
#    sign_cert.sh --ca-dir ./daemon/certs --server build --deploy ../servers/build
# ============================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

CA_DIR=""
OUT_DIR=""
MODE=""           # "daemon" or "server"
SERVER_ID=""
DEPLOY_DIR=""
DAEMON_CONFIG="$SCRIPT_DIR/daemon.conf"
CLIENT_CONFIG="$SCRIPT_DIR/client.conf"
FORCE=false

usage() {
    grep -E '^#( |$)' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --ca-dir)        CA_DIR="$2";         shift 2 ;;
        --out)           OUT_DIR="$2";        shift 2 ;;
        --daemon)        MODE="daemon";       shift   ;;
        --server)        MODE="server"; SERVER_ID="$2"; shift 2 ;;
        --daemon-config) DAEMON_CONFIG="$2";  shift 2 ;;
        --client-config) CLIENT_CONFIG="$2";  shift 2 ;;
        --deploy)        DEPLOY_DIR="$2";     shift 2 ;;
        --force)         FORCE=true;          shift   ;;
        -h|--help)       usage 0 ;;
        *) echo "[ERROR] Unknown argument: $1"; usage 1 ;;
    esac
done

[[ -z "$CA_DIR" ]] && { echo "[ERROR] --ca-dir <dir> is required."; usage 1; }
[[ -z "$MODE" ]]   && { echo "[ERROR] Either --daemon or --server <id> is required."; usage 1; }

# Default --out to --ca-dir
OUT_DIR="${OUT_DIR:-$CA_DIR}"

if [[ ! -f "$CA_DIR/ca.key" || ! -f "$CA_DIR/ca.crt" ]]; then
    echo "[ERROR] CA not found in $CA_DIR (expected ca.key and ca.crt)."
    echo "        Run gen_ca.sh --out $CA_DIR first."
    exit 1
fi

if ! command -v openssl &>/dev/null; then
    echo "[ERROR] openssl is required but not found in PATH."
    echo "        Windows: install Git for Windows (includes OpenSSL) or standalone OpenSSL."
    exit 1
fi

mkdir -p "$OUT_DIR"

# ── Daemon server certificate ────────────────────────────────
if [[ "$MODE" == "daemon" ]]; then
    if [[ ! -f "$DAEMON_CONFIG" ]]; then
        echo "[ERROR] Daemon config not found: $DAEMON_CONFIG"
        echo "        Pass --daemon-config <file> or create $SCRIPT_DIR/daemon.conf"
        exit 1
    fi

    # shellcheck source=daemon.conf
    source "$DAEMON_CONFIG"

    : "${DAEMON_CN:?daemon.conf is missing DAEMON_CN}"
    : "${DAEMON_ORG:?daemon.conf is missing DAEMON_ORG}"
    : "${DAEMON_DAYS:?daemon.conf is missing DAEMON_DAYS}"
    : "${DAEMON_KEY_BITS:?daemon.conf is missing DAEMON_KEY_BITS}"
    : "${DAEMON_SANS:?daemon.conf is missing DAEMON_SANS}"

    if [[ -f "$OUT_DIR/server.key" ]] && ! $FORCE; then
        echo "[sign_cert] Daemon server cert already exists at $OUT_DIR/server.key — skipping. (use --force to regenerate)"
        exit 0
    fi

    echo "[sign_cert] Generating daemon server certificate (CN=$DAEMON_CN)..."
    openssl genrsa -out "$OUT_DIR/server.key" "$DAEMON_KEY_BITS" 2>/dev/null
    MSYS_NO_PATHCONV=1 openssl req -new \
        -key "$OUT_DIR/server.key" \
        -out "$OUT_DIR/server.csr" \
        -subj "/CN=$DAEMON_CN/O=$DAEMON_ORG"

    # Join DAEMON_SANS array into a comma-separated SAN extension string
    SAN_FILE="$(mktemp)"
    printf "subjectAltName=%s" "$(IFS=,; echo "${DAEMON_SANS[*]}")" > "$SAN_FILE"

    openssl x509 -req -days "$DAEMON_DAYS" \
        -in "$OUT_DIR/server.csr" \
        -CA "$CA_DIR/ca.crt" \
        -CAkey "$CA_DIR/ca.key" \
        -CAcreateserial \
        -extfile "$SAN_FILE" \
        -out "$OUT_DIR/server.crt" 2>/dev/null

    rm -f "$OUT_DIR/server.csr" "$SAN_FILE"
    chmod 600 "$OUT_DIR/server.key"

    echo "[sign_cert] Daemon server cert generated:"
    echo "  $OUT_DIR/server.crt"
    echo "  $OUT_DIR/server.key"
    echo "  SANs: $(IFS=,; echo "${DAEMON_SANS[*]}")"

# ── Client (game server) certificate ────────────────────────
elif [[ "$MODE" == "server" ]]; then
    if [[ ! -f "$CLIENT_CONFIG" ]]; then
        echo "[ERROR] Client config not found: $CLIENT_CONFIG"
        echo "        Pass --client-config <file> or create $SCRIPT_DIR/client.conf"
        exit 1
    fi

    # shellcheck source=client.conf
    source "$CLIENT_CONFIG"

    : "${CLIENT_ORG:?client.conf is missing CLIENT_ORG}"
    : "${CLIENT_DAYS:?client.conf is missing CLIENT_DAYS}"
    : "${CLIENT_KEY_BITS:?client.conf is missing CLIENT_KEY_BITS}"

    SERVER_CERTS_DIR="$OUT_DIR/servers"
    mkdir -p "$SERVER_CERTS_DIR"

    if [[ -f "$SERVER_CERTS_DIR/$SERVER_ID.key" ]] && ! $FORCE; then
        echo "[sign_cert] Client cert for '$SERVER_ID' already exists — skipping. (use --force to regenerate)"
        exit 0
    fi

    echo "[sign_cert] Generating client certificate for server '$SERVER_ID' (CN=$SERVER_ID)..."
    openssl genrsa -out "$SERVER_CERTS_DIR/$SERVER_ID.key" "$CLIENT_KEY_BITS" 2>/dev/null
    MSYS_NO_PATHCONV=1 openssl req -new \
        -key "$SERVER_CERTS_DIR/$SERVER_ID.key" \
        -out "$SERVER_CERTS_DIR/$SERVER_ID.csr" \
        -subj "/CN=$SERVER_ID/O=$CLIENT_ORG"

    openssl x509 -req -days "$CLIENT_DAYS" \
        -in "$SERVER_CERTS_DIR/$SERVER_ID.csr" \
        -CA "$CA_DIR/ca.crt" \
        -CAkey "$CA_DIR/ca.key" \
        -CAcreateserial \
        -out "$SERVER_CERTS_DIR/$SERVER_ID.crt" 2>/dev/null

    rm -f "$SERVER_CERTS_DIR/$SERVER_ID.csr"
    chmod 600 "$SERVER_CERTS_DIR/$SERVER_ID.key"

    echo "[sign_cert] Client cert for '$SERVER_ID' generated:"
    echo "  $SERVER_CERTS_DIR/$SERVER_ID.crt"
    echo "  $SERVER_CERTS_DIR/$SERVER_ID.key"

    # ── Deploy ───────────────────────────────────────────────
    if [[ -n "$DEPLOY_DIR" ]]; then
        TARGET="$DEPLOY_DIR"
        mkdir -p "$TARGET"
        cp "$CA_DIR/ca.crt"                       "$TARGET/multiserver_ca.crt"
        cp "$SERVER_CERTS_DIR/$SERVER_ID.crt"     "$TARGET/multiserver_client.crt"
        cp "$SERVER_CERTS_DIR/$SERVER_ID.key"     "$TARGET/multiserver_client.key"
        echo
        echo "[sign_cert] Deployed to: $TARGET"
        echo "  multiserver_ca.crt     — CA cert (verifies the daemon's identity)"
        echo "  multiserver_client.crt — this server's certificate (authenticates to daemon)"
        echo "  multiserver_client.key — this server's private key  (keep this secret!)"
    else
        echo
        echo "  Deploy manually to the game server:"
        echo "    cp $CA_DIR/ca.crt                          <server_dir>/garrysmod/multiserver_ca.crt"
        echo "    cp $SERVER_CERTS_DIR/$SERVER_ID.crt   <server_dir>/garrysmod/multiserver_client.crt"
        echo "    cp $SERVER_CERTS_DIR/$SERVER_ID.key   <server_dir>/garrysmod/multiserver_client.key"
    fi
fi
