-- ─── Multi-Server Connector ────────────────────────────────────────────────
pcall( function() require("sebrp_multiserver") end)

-- deactivated
if not MultiServer or true then
    print("[MultiServer] ERROR: Failed to load binary module (sebrp_multiserver)")
    return
end

print("[MultiServer] Binary module loaded successfully")

-- ─── Configuration ───────────────────────────────────────────────────────────
-- Read from environment variables when available (Docker / startup scripts),
-- fall back to hardcoded defaults.  GLua's os.getenv is removed for security,
-- so we use a helper provided by the Rust binary module.
local DAEMON_ADDRESS   = MultiServer.GetEnv("MULTISERVER_DAEMON_ADDR")   or "127.0.0.1:50051"
local SERVER_ID        = MultiServer.GetEnv("MULTISERVER_SERVER_ID")     or "{{SERVER_ID}}"
local DISPLAY_NAME     = GetHostName()
local MAX_PLAYERS      = game.MaxPlayers()

-- Paths to the mTLS certificates (relative to the garrysmod/ folder)
-- Generated with: bash gen_certs.sh <server_id> --deploy <server_dir>
local CA_CERT_PATH     = "garrysmod/multiserver_ca.crt"
local CLIENT_CERT_PATH = "garrysmod/multiserver_client.crt"
local CLIENT_KEY_PATH  = "garrysmod/multiserver_client.key"
-- Must match the CN in the daemon's server certificate (default: multiserver-daemon)
local TLS_SERVER_NAME  = "multiserver-daemon"

-- ─── Connect on server start ─────────────────────────────────────────────────
print("[MultiServer] Connecting to daemon at " .. DAEMON_ADDRESS .. " as '" .. SERVER_ID .. "'...")
MultiServer.Connect(
    DAEMON_ADDRESS,
    SERVER_ID,
    DISPLAY_NAME,
    game.GetMap(),
    engine.ActiveGamemode(),
    MAX_PLAYERS,
    CA_CERT_PATH,
    CLIENT_CERT_PATH,
    CLIENT_KEY_PATH,
    TLS_SERVER_NAME
)

-- ─── Keep player count in sync ───────────────────────────────────────────────
timer.Create("MultiServer_Heartbeat", 30, 0, function()
    local count = player.GetCount()
    MultiServer.UpdatePlayerCount(count)
    print("[MultiServer] Heartbeat sent — player count: " .. count)
end)

-- ─── Lifecycle hooks ─────────────────────────────────────────────────────────
hook.Add("MultiServer_Connected", "MultiServer_Log", function(session_id)
    print("[MultiServer] ✓ Connected to daemon — session: " .. tostring(session_id))
end)

hook.Add("MultiServer_ConnectError", "MultiServer_Log", function(err)
    print("[MultiServer] ✗ Connection error: " .. tostring(err))
end)

hook.Add("MultiServer_Disconnected", "MultiServer_Log", function()
    print("[MultiServer] Disconnected from daemon")
end)

-- ─── Error reporting ──────────────────────────────────────────────────────────
hook.Add("MultiServer_Error", "MultiServer_Log", function(context, message)
    print("[MultiServer] ERROR [" .. tostring(context) .. "]: " .. tostring(message))
end)

-- ─── Server list response ─────────────────────────────────────────────────────
hook.Add("MultiServer_ServerList", "MultiServer_Log", function(servers_json)
    print("[MultiServer] Server list received: " .. tostring(servers_json))
end)

-- ─── Example: broadcast player join / leave events ────────────────────────────
-- MultiServer.SendEvent(hookName, argsTable)
-- All other servers will call hook.Run(hookName, sourceServerId, ...argsTable)

hook.Add("PlayerInitialSpawn", "MultiServer_PlayerJoin", function(ply)
    MultiServer.SendEvent("MultiServer_PlayerJoin", {
        { steam_id = ply:SteamID64(), name = ply:Nick() },
    })
    print("[MultiServer] Broadcast MultiServer_PlayerJoin for " .. ply:Nick())
end)

hook.Add("PlayerDisconnected", "MultiServer_PlayerLeave", function(ply)
    MultiServer.SendEvent("MultiServer_PlayerLeave", {
        { steam_id = ply:SteamID64(), name = ply:Nick() },
    })
    print("[MultiServer] Broadcast MultiServer_PlayerLeave for " .. ply:Nick())
end)

hook.Add("OnPlayerChat", "MultiServer_Chat", function( ply, text, teamChat, isDead )
    MultiServer.SendEvent("MultiServer_ClientChat", {
        { steam_id = ply:SteamID64(), name = ply:Nick(), message = text, team_chat = teamChat },
    })
    print("[MultiServer] Broadcast MultiServer_Chat from " .. ply:Nick() .. ": " .. text)
end)

-- ─── Example: receiving cross-server events ───────────────────────────────────
-- Any hook fired via MultiServer.SendEvent on another server arrives here as
-- hook.Run(hookName, sourceServerId, argsTable)
-- The hooks below show how to receive the player join/leave examples above.

hook.Add("MultiServer_PlayerJoin", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Player joined on '" .. source_id .. "': " .. tostring(data.name))
end)

hook.Add("MultiServer_PlayerLeave", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Player left on '" .. source_id .. "': " .. tostring(data.name))
end)

-- ─── Network-wide player count (broadcast by daemon every 60 s) ───────────────
hook.Add("MultiServer_NetworkCount", "MultiServer_Receive", function(total)
    print("[MultiServer] Network player count: " .. tostring(total))
end)

hook.Add("MultiServer_Chat", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Chat message from '" .. source_id .. "' - [" .. tostring(data.steam_id) .. "] " .. tostring(data.name) .. ": " .. tostring(data.message))
end)

hook.Add("MultiServer_ClientChat", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Chat message from '" .. source_id .. "' - [" .. tostring(data.steam_id) .. "] " .. tostring(data.name) .. ": " .. tostring(data.message))
end)