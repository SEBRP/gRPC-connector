#!/usr/bin/env bash
set -euo pipefail

# ============================================================
#  MultiServer — Generate Certificate Authority
#
#  Usage:
#    gen_ca.sh --out <dir> [options]
#
#  Required:
#    --out <dir>        Directory to write ca.key and ca.crt into
#
#  Options:
#    --config <file>    CA config file (default: <script_dir>/ca.conf)
#    --force            Regenerate CA even if it already exists
#    -h, --help         Show this help
#
#  Example:
#    gen_ca.sh --out ./daemon/certs
# ============================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

OUT_DIR=""
CONFIG_FILE="$SCRIPT_DIR/ca.conf"
FORCE=false

usage() {
    grep -E '^#( |$)' "$0" | sed 's/^# \{0,1\}//'
    exit "${1:-0}"
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --out)    OUT_DIR="$2";     shift 2 ;;
        --config) CONFIG_FILE="$2"; shift 2 ;;
        --force)  FORCE=true;       shift   ;;
        -h|--help) usage 0 ;;
        *) echo "[ERROR] Unknown argument: $1"; usage 1 ;;
    esac
done

[[ -z "$OUT_DIR" ]] && { echo "[ERROR] --out <dir> is required."; usage 1; }

if [[ ! -f "$CONFIG_FILE" ]]; then
    echo "[ERROR] Config file not found: $CONFIG_FILE"
    echo "        Pass --config <file> or create $SCRIPT_DIR/ca.conf"
    exit 1
fi

# shellcheck source=ca.conf
source "$CONFIG_FILE"

: "${CA_CN:?ca.conf is missing CA_CN}"
: "${CA_ORG:?ca.conf is missing CA_ORG}"
: "${CA_DAYS:?ca.conf is missing CA_DAYS}"
: "${CA_KEY_BITS:?ca.conf is missing CA_KEY_BITS}"

if ! command -v openssl &>/dev/null; then
    echo "[ERROR] openssl is required but not found in PATH."
    echo "        Windows: install Git for Windows (includes OpenSSL) or standalone OpenSSL."
    exit 1
fi

mkdir -p "$OUT_DIR"

if [[ -f "$OUT_DIR/ca.key" ]] && ! $FORCE; then
    echo "[gen_ca] CA already exists at $OUT_DIR/ca.key — skipping. (use --force to regenerate)"
    exit 0
fi

echo "[gen_ca] Generating CA (${CA_KEY_BITS}-bit RSA, ${CA_DAYS}-day validity)..."
openssl genrsa -out "$OUT_DIR/ca.key" "$CA_KEY_BITS" 2>/dev/null
MSYS_NO_PATHCONV=1 openssl req -new -x509 -days "$CA_DAYS" \
    -key "$OUT_DIR/ca.key" \
    -out "$OUT_DIR/ca.crt" \
    -subj "/CN=$CA_CN/O=$CA_ORG"
chmod 600 "$OUT_DIR/ca.key"

echo "[gen_ca] Done:"
echo "  $OUT_DIR/ca.crt"
echo "  $OUT_DIR/ca.key  (keep this secret!)"
