require("sebrp_multiserver")

if not MultiServer then
    print("[MultiServer] ERROR: Failed to load binary module (sebrp_multiserver)")
    return
end

print("[MultiServer] Binary module loaded successfully")

local DAEMON_ADDRESS   = "127.0.0.1:50051"
local SERVER_ID        = "{{SERVER_ID}}"

local TLS = {
    ca_cert  = "garrysmod/multiserver_ca.crt",
    cert     = "garrysmod/multiserver_client.crt",
    key      = "garrysmod/multiserver_client.key",
    server_name = "multiserver-daemon",
}

timer.Create("MultiServer_AwaitIP", 1, 0, function()
    local ip = game.GetIPAddress()
    if not (ip and #ip > 0
        and not ip:StartWith("0.0.0.0")
        and not ip:StartWith("localhost")
        and not ip:StartWith("loopback")) then
        return
    end

    timer.Remove("MultiServer_AwaitIP")

    print("[MultiServer] IP resolved: " .. ip .. " — connecting to daemon as '" .. SERVER_ID .. "'...")

    MultiServer.Connect(
        DAEMON_ADDRESS,
        SERVER_ID,
        ip,
        GetHostName(),
        game.GetMap(),
        engine.ActiveGamemode(),
        game.MaxPlayers(),
        TLS
    )
end)

-- ─── Example: broadcast player join / leave events ────────────────────────────
-- MultiServer.SendEvent(hookName, argsTable)
-- All other servers will call hook.Run(hookName, sourceServerId, ...argsTable)

hook.Add("PlayerInitialSpawn", "MultiServer_PlayerJoin", function(ply)
    MultiServer.SendEvent("MultiServer_PlayerJoin", {
        { steam_id = ply:SteamID64(), name = ply:Nick() },
    })
end)

hook.Add("PlayerDisconnected", "MultiServer_PlayerLeave", function(ply)
    MultiServer.SendEvent("MultiServer_PlayerLeave", {
        { steam_id = ply:SteamID64(), name = ply:Nick() },
    })
end)

hook.Add("PlayerSay", "MultiServer_Chat", function( sender, text, teamChat )
    MultiServer.SendEvent("MultiServer_Chat", {
        { steam_id = sender:SteamID64(), name = sender:Nick(), message = text, team_chat = teamChat },
    })
end)

hook.Add("MultiServer_PlayerJoin", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Player joined on '" .. source_id .. "': " .. tostring(data.name))
end)

hook.Add("MultiServer_PlayerLeave", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Player left on '" .. source_id .. "': " .. tostring(data.name))
end)


hook.Add("MultiServer_Chat", "MultiServer_Receive", function(source_id, data)
    print("[MultiServer] Chat message from '" .. source_id .. "' - [" .. tostring(data.steam_id) .. "] " .. tostring(data.name) .. ": " .. tostring(data.message))
end)
