#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEMPLATE_DIR="$SCRIPT_DIR/template"
SERVERS_DIR="$SCRIPT_DIR/servers"

echo "Updating servers from template..."
echo "Template: $TEMPLATE_DIR"
echo "Servers:  $SERVERS_DIR"
echo

COUNT=0

for SERVER_DIR in "$SERVERS_DIR"/*/; do
    SERVER_ID="$(basename "$SERVER_DIR")"
    LUA="$SERVER_DIR/garrysmod/lua/autorun/server/multi_server_sebrp.lua"

    echo "[$SERVER_ID] Copying template files..."
    cp -r "$TEMPLATE_DIR/." "$SERVER_DIR" || echo "[$SERVER_ID] [WARN] Some files could not be copied (they may be in use by a running server)."

    if [[ ! -f "$LUA" ]]; then
        echo "[$SERVER_ID] Skipping config (multiserver lua not found)."
        echo
        COUNT=$((COUNT + 1))
        continue
    fi

    echo "[$SERVER_ID] Applying server config (SERVER_ID=$SERVER_ID)..."
    sed -i "s/{{SERVER_ID}}/$SERVER_ID/g" "$LUA"
    echo "[$SERVER_ID] Done."
    echo

    COUNT=$((COUNT + 1))
done

echo "Done. Updated $COUNT server(s)."
