#!/usr/bin/env bash
set -euo pipefail

# ============================================================
#  MultiServer Certificate Generator
#
#  Usage:
#    bash gen_certs.sh                              — generate CA + daemon server cert only
#    bash gen_certs.sh <server_id>                  — also generate a client cert for <server_id>
#    bash gen_certs.sh <server_id> --deploy <dir>   — generate + deploy to <dir>/garrysmod/data/multiserver/
# ============================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CERTS_DIR="$SCRIPT_DIR/daemon/certs"

# ── Check for openssl ────────────────────────────────────────
if ! command -v openssl &>/dev/null; then
    echo "[ERROR] openssl is required but not found in PATH."
    echo "        Windows: install Git for Windows (includes OpenSSL) or standalone OpenSSL."
    exit 1
fi

mkdir -p "$CERTS_DIR"

# ── CA ───────────────────────────────────────────────────────
if [[ ! -f "$CERTS_DIR/ca.key" ]]; then
    echo "[gen_certs] Generating CA key and certificate (4096-bit RSA, 10-year validity)..."
    openssl genrsa -out "$CERTS_DIR/ca.key" 4096 2>/dev/null
    openssl req -new -x509 -days 3650 \
        -key "$CERTS_DIR/ca.key" \
        -out "$CERTS_DIR/ca.crt" \
        -subj "/CN=MultiServer-CA/O=MultiServer"
    chmod 600 "$CERTS_DIR/ca.key"
    echo "[gen_certs] CA generated:"
    echo "  $CERTS_DIR/ca.crt"
    echo "  $CERTS_DIR/ca.key  (keep this secret!)"
else
    echo "[gen_certs] CA already exists, skipping."
fi

# ── Daemon server cert ───────────────────────────────────────
if [[ ! -f "$CERTS_DIR/server.key" ]]; then
    echo "[gen_certs] Generating daemon server certificate (CN=multiserver-daemon)..."
    openssl genrsa -out "$CERTS_DIR/server.key" 2048 2>/dev/null
    openssl req -new \
        -key "$CERTS_DIR/server.key" \
        -out "$CERTS_DIR/server.csr" \
        -subj "/CN=multiserver-daemon/O=MultiServer"

    # Write SANs to a temp file (process substitution not portable on all Windows shells)
    SAN_FILE="$(mktemp)"
    printf "subjectAltName=IP:127.0.0.1,DNS:localhost,DNS:multiserver-daemon" > "$SAN_FILE"

    openssl x509 -req -days 3650 \
        -in "$CERTS_DIR/server.csr" \
        -CA "$CERTS_DIR/ca.crt" \
        -CAkey "$CERTS_DIR/ca.key" \
        -CAcreateserial \
        -extfile "$SAN_FILE" \
        -out "$CERTS_DIR/server.crt" 2>/dev/null

    rm -f "$CERTS_DIR/server.csr" "$SAN_FILE"
    chmod 600 "$CERTS_DIR/server.key"
    echo "[gen_certs] Daemon server cert generated:"
    echo "  $CERTS_DIR/server.crt"
    echo "  $CERTS_DIR/server.key"
else
    echo "[gen_certs] Daemon server cert already exists, skipping."
fi

echo

# ── Per-server client cert ───────────────────────────────────
SERVER_ID="${1:-}"
if [[ -z "$SERVER_ID" ]]; then
    echo "  To generate a client cert for a game server:"
    echo "    bash gen_certs.sh <server_id>"
    echo "    bash gen_certs.sh <server_id> --deploy <server_dir>"
    exit 0
fi

DEPLOY_DIR="${3:-}"
SERVER_CERTS_DIR="$CERTS_DIR/servers"
mkdir -p "$SERVER_CERTS_DIR"

echo "[gen_certs] Generating client certificate for server '$SERVER_ID' (CN=$SERVER_ID)..."
openssl genrsa -out "$SERVER_CERTS_DIR/$SERVER_ID.key" 2048 2>/dev/null
openssl req -new \
    -key "$SERVER_CERTS_DIR/$SERVER_ID.key" \
    -out "$SERVER_CERTS_DIR/$SERVER_ID.csr" \
    -subj "/CN=$SERVER_ID/O=MultiServer"

openssl x509 -req -days 3650 \
    -in "$SERVER_CERTS_DIR/$SERVER_ID.csr" \
    -CA "$CERTS_DIR/ca.crt" \
    -CAkey "$CERTS_DIR/ca.key" \
    -CAcreateserial \
    -out "$SERVER_CERTS_DIR/$SERVER_ID.crt" 2>/dev/null

rm -f "$SERVER_CERTS_DIR/$SERVER_ID.csr"
chmod 600 "$SERVER_CERTS_DIR/$SERVER_ID.key"

echo "[gen_certs] Client cert for '$SERVER_ID' generated:"
echo "  $SERVER_CERTS_DIR/$SERVER_ID.crt"
echo "  $SERVER_CERTS_DIR/$SERVER_ID.key"

# ── Deploy ───────────────────────────────────────────────────
if [[ "${2:-}" == "--deploy" && -n "$DEPLOY_DIR" ]]; then
    TARGET="$DEPLOY_DIR/garrysmod"
    mkdir -p "$TARGET"
    cp "$CERTS_DIR/ca.crt"                   "$TARGET/multiserver_ca.crt"
    cp "$SERVER_CERTS_DIR/$SERVER_ID.crt"    "$TARGET/multiserver_client.crt"
    cp "$SERVER_CERTS_DIR/$SERVER_ID.key"    "$TARGET/multiserver_client.key"
    echo
    echo "[gen_certs] Deployed to: $TARGET"
    echo "  multiserver_ca.crt     — CA cert (verifies the daemon's identity)"
    echo "  multiserver_client.crt — this server's certificate (authenticates to daemon)"
    echo "  multiserver_client.key — this server's private key  (keep this secret!)"
else
    echo
    echo "  Deploy manually to the game server:"
    echo "    cp $CERTS_DIR/ca.crt                    <server_dir>/garrysmod/multiserver_ca.crt"
    echo "    cp $SERVER_CERTS_DIR/$SERVER_ID.crt <server_dir>/garrysmod/multiserver_client.crt"
    echo "    cp $SERVER_CERTS_DIR/$SERVER_ID.key <server_dir>/garrysmod/multiserver_client.key"
fi
