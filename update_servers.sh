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

    # Only check files that were just copied from the template
    echo "[$SERVER_ID] Applying server config to all template files..."
    REPLACED=0
    while IFS= read -r -d '' TMPL_FILE; do
        # Derive the destination path from the template-relative path
        REL="${TMPL_FILE#$TEMPLATE_DIR/}"
        DEST="$SERVER_DIR/$REL"
        if grep -qF "{{SERVER_ID}}" "$DEST" 2>/dev/null; then
            sed -i "s/{{SERVER_ID}}/$SERVER_ID/g" "$DEST"
            REPLACED=$((REPLACED + 1))
        fi
    done < <(find "$TEMPLATE_DIR" -type f -print0)

    if [[ $REPLACED -eq 0 ]]; then
        echo "[$SERVER_ID] No files contained placeholders."
    else
        echo "[$SERVER_ID] Replaced placeholders in $REPLACED file(s)."
    fi
    echo

    COUNT=$((COUNT + 1))
done

echo "Done. Updated $COUNT server(s)."
