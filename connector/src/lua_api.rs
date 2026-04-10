use std::sync::{LazyLock, Mutex};
use std::time::Instant;
use gmod::lua::State;
use crate::runtime::{self, Command, Response};

static LAST_PLAYER_SIDS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static NETWORK_PLAYERS_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static SERVER_LIST_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static ROUTING_RULES_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static PROXY_LIST_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static PROXY_LIST: LazyLock<Mutex<Vec<runtime::ProxyEntry>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// `sv_password` read once at module load time.  The password is unlikely to
/// change while the server is running, and `GetConVar("sv_password")` is
/// blocked in server-side Lua, so reading the cfg file once is sufficient.
static SV_PASSWORD: LazyLock<String> = LazyLock::new(read_sv_password);

static LAST_SERVER_INFO: LazyLock<Mutex<(i32, Instant)>> =
    LazyLock::new(|| Mutex::new((-1, Instant::now())));

const SERVER_INFO_POLL_SECS: u64 = 15;

#[lua_function]
unsafe fn connect(lua: State) -> i32 {
    let address   = lua.check_string(1).to_string();
    let server_id = lua.check_string(2).to_string();

    lua.check_table(3);
    let tls_idx = 3;

    lua.get_field(tls_idx, lua_string!("ca_cert"));
    let ca_cert_path = lua.check_string(-1).to_string();
    lua.pop();

    lua.get_field(tls_idx, lua_string!("cert"));
    let cert_path = lua.check_string(-1).to_string();
    lua.pop();

    lua.get_field(tls_idx, lua_string!("key"));
    let key_path = lua.check_string(-1).to_string();
    lua.pop();

    lua.get_field(tls_idx, lua_string!("server_name"));
    let tls_server_name = lua.check_string(-1).to_string();
    lua.pop();

    // Pull server info directly from gmod globals instead of forcing the
    // Lua side to pass them as arguments.
    let info = read_server_info(lua);
    let server_address = info.server_address;
    let hostname       = info.hostname;
    let map            = info.map;
    let gamemode       = info.gamemode;
    let max_players    = info.max_players;

    runtime::send_command(Command::Connect {
        address,
        server_id,
        server_address,
        hostname,
        map,
        gamemode,
        max_players,
        ca_cert_path,
        cert_path,
        key_path,
        tls_server_name,
    });

    0
}

#[lua_function]
unsafe fn disconnect(_lua: State) -> i32 {
    runtime::send_command(Command::Disconnect);
    0
}

// ─── Lua function: MultiServer.SendEvent(hook_name, args_table) ──────────
// args_table is serialised to a JSON array and forwarded to all other servers.
// On receiving servers hook.Run(hook_name, source_server_id, table.unpack(args)) is called.

#[lua_function]
unsafe fn send_event(lua: State) -> i32 {
    let hook_name = lua.check_string(1).to_string();
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("TableToJSON"));
    lua.push_value(2);
    lua.pcall_ignore(1, 1);
    let args_json = lua.get_string(-1)
        .map(|s| s.to_string())
        .unwrap_or_else(|| "[]".to_string());
    lua.pop(); // pop result
    lua.pop(); // pop util table

    runtime::send_command(Command::SendEvent {
        hook_name,
        args_json,
    });

    0
}

#[lua_function]
unsafe fn get_server_list(_lua: State) -> i32 {
    runtime::send_command(Command::GetServerList);
    0
}

// ─── Lua function: MultiServer.GetNetworkPlayers() ────────
/// Returns a Lua table decoded from the last received network-player mapping.
/// Format: `{ { server_id="main", steam_ids={"76561198...", ...} }, ... }`
/// The total network player count can be derived from `#entry.steam_ids`.
#[lua_function]
unsafe fn get_network_players(lua: State) -> i32 {
    let json = NETWORK_PLAYERS_JSON.lock().unwrap().clone();
    if json.is_empty() {
        lua.new_table();
        return 1;
    }
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("JSONToTable"));
    lua.push_string(&json);
    lua.pcall_ignore(1, 1);
    1 // util table below is discarded with the frame
}

// ─── Lua function: MultiServer.RequestNetworkPlayers() ───
/// Sends an explicit RPC request to the daemon for a fresh network-player
/// mapping.  The result is delivered via the same
/// `GetNetworkPlayers()` cache on the next Think tick.
#[lua_function]
unsafe fn request_network_players(_lua: State) -> i32 {
    runtime::send_command(Command::GetNetworkPlayers);
    0
}

// ─── Lua function: MultiServer.GetConnectedServers() ───
/// Returns a table of all servers currently registered with the daemon,
/// decoded from the last received server-list broadcast.
#[lua_function]
unsafe fn get_connected_servers(lua: State) -> i32 {
    let json = SERVER_LIST_JSON.lock().unwrap().clone();
    if json.is_empty() {
        lua.new_table();
        return 1;
    }
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("JSONToTable"));
    lua.push_string(&json);
    lua.pcall_ignore(1, 1); // stack: [util, decoded_table]
    1 // Lua runtime takes the top value; util below is discarded with the frame
}

#[lua_function]
unsafe fn think(lua: State) -> i32 {
    lua.get_global(lua_string!("player"));
    lua.get_field(-1, lua_string!("GetHumans"));
    lua.pcall_ignore(0, 1);               // stack: [..., player_lib, players_list]
    let list_idx = lua.get_top();
    let count = lua.len(list_idx);
    let mut current_sids: Vec<String> = Vec::with_capacity(count as usize);
    for i in 1..=count {
        lua.raw_geti(list_idx, i);                      // push ply
        lua.get_field(-1, lua_string!("SteamID64"));    // push method
        lua.push_value(-2);                             // push ply as self
        lua.pcall_ignore(1, 1);                         // call :SteamID64() → sid
        if let Some(sid) = lua.get_string(-1) {
            let s = sid.to_string();
            if !s.is_empty() && s != "0" {
                current_sids.push(s);
            }
        }
        lua.pop(); // pop sid
        lua.pop(); // pop ply
    }
    lua.pop(); // pop players_list
    lua.pop(); // pop player_lib

    current_sids.sort_unstable();
    {
        let mut last = LAST_PLAYER_SIDS.lock().unwrap();
        if *last != current_sids {
            *last = current_sids.clone();
            drop(last);
            runtime::send_command(Command::UpdatePlayers { sids: current_sids });
        }
    }

    // ── Poll bot count (throttled to ~15s) ────────────────────────────
    {
        let mut info = LAST_SERVER_INFO.lock().unwrap();
        if info.1.elapsed().as_secs() >= SERVER_INFO_POLL_SECS {
            // player.GetBots()
            lua.get_global(lua_string!("player"));
            lua.get_field(-1, lua_string!("GetBots"));
            lua.pcall_ignore(0, 1);
            let bot_count = lua.len(lua.get_top()) as i32;
            lua.pop(); // pop bots list
            lua.pop(); // pop player lib

            if bot_count != info.0 {
                info.0 = bot_count;
                let password = SV_PASSWORD.clone();
                runtime::send_command(Command::UpdateServerInfo { bot_count, password });
            }
            info.1 = Instant::now();
        }
    }

    let responses = runtime::drain_responses();

    for resp in responses {
        match resp {
            Response::Connected { session_id } => {
                crate::output::connected(&session_id);
            }
            Response::ConnectError { error } => {
                crate::output::connect_error(&error);
            }
            Response::Disconnected => {
                crate::output::disconnected();
            }
            Response::EventReceived {
                source_server_id,
                hook_name,
                args_json,
            } => {
                // Convert the JSON args array back to a Lua table, then call
                // hook.Run(hook_name, source_server_id, table.unpack(args))
                // We push all args individually so GMod hooks receive them as varargs.

                // 1. Decode args_json → Lua table via util.JSONToTable
                lua.get_global(lua_string!("util"));
                lua.get_field(-1, lua_string!("JSONToTable"));
                lua.push_string(&args_json);
                lua.pcall_ignore(1, 1); // stack: util, args_table_or_nil
                let args_table_idx = lua.get_top();
                let has_args = lua.is_table(args_table_idx);

                // 2. Count args if we have them
                let arg_count = if has_args {
                    lua.len(args_table_idx)
                } else {
                    0
                };

                // 3. hook.Run(hook_name, source_server_id, arg1, arg2, ...)
                lua.get_global(lua_string!("hook"));
                lua.get_field(-1, lua_string!("Run"));
                lua.push_string(&hook_name);
                lua.push_string(&source_server_id);

                // Push each arg from the table
                for i in 1..=arg_count {
                    lua.raw_geti(args_table_idx, i);
                }

                lua.pcall_ignore(2 + arg_count, 0);
                lua.pop(); // pop hook table

                // Clean up args_table and util table from stack
                lua.pop(); // args_table
                lua.pop(); // util table
            }
            Response::NetworkPlayers { entries } => {
                if let Ok(json) = serde_json::to_string(&entries) {
                    *NETWORK_PLAYERS_JSON.lock().unwrap() = json;
                }
            }
            Response::ServerList { servers } => {
                crate::output::server_list_received(servers.len());
                if let Ok(json) = serde_json::to_string(&servers) {
                    *SERVER_LIST_JSON.lock().unwrap() = json;
                }
            }
            Response::RoutingRules { rules } => {
                if let Ok(json) = serde_json::to_string(&rules) {
                    *ROUTING_RULES_JSON.lock().unwrap() = json.clone();

                    // Fire hook.Run("MultiServer_RoutingRules", rules_table)
                    lua.get_global(lua_string!("hook"));
                    lua.get_field(-1, lua_string!("Run"));
                    lua.push_string("MultiServer_RoutingRules");

                    // Decode JSON → Lua table
                    lua.get_global(lua_string!("util"));
                    lua.get_field(-1, lua_string!("JSONToTable"));
                    lua.push_string(&json);
                    lua.pcall_ignore(1, 1); // stack: hook, Run, "MultiServer_RoutingRules", util, rules_table
                    lua.remove(-2); // remove util — stack: hook, Run, "MultiServer_RoutingRules", rules_table

                    lua.pcall_ignore(2, 0); // hook.Run("MultiServer_RoutingRules", rules_table)
                    lua.pop(); // pop hook table
                }
            }
            Response::ProxyList { proxies } => {
                if let Ok(json) = serde_json::to_string(&proxies) {
                    *PROXY_LIST_JSON.lock().unwrap() = json;
                }
                *PROXY_LIST.lock().unwrap() = proxies;
            }
            Response::TransferResult { accepted, error } => {
                // Fire hook.Run("MultiServer_TransferResult", accepted, error)
                lua.get_global(lua_string!("hook"));
                lua.get_field(-1, lua_string!("Run"));
                lua.push_string("MultiServer_TransferResult");
                lua.push_boolean(accepted);
                lua.push_string(&error);
                lua.pcall_ignore(3, 0);
                lua.pop(); // pop hook table
            }
            Response::Error { context, message } => {
                crate::output::error(&context, &message);
            }
        }
    }

    0
}

/// MultiServer.GetPlayerRealIP(steam_id_64) -> string|nil
/// Returns the real client IP for a player, or nil if unknown.
/// Populated by the proxy's ReportClientConnect → daemon → __MultiServer_ClientRealIP event.
#[lua_function]
unsafe fn get_player_real_ip(lua: State) -> i32 {
    let steam_id = lua.check_string(1).to_string();
    match crate::real_ip::get(&steam_id) {
        Some(ip) => {
            lua.push_string(&ip);
            1
        }
        None => {
            lua.push_nil();
            1
        }
    }
}

/// MultiServer.GetEnv(name) -> string|nil
/// Reads an OS environment variable.  Returns nil when unset.
/// GLua's os.getenv is removed for security — this exposes it from native code.
#[lua_function]
unsafe fn get_env(lua: State) -> i32 {
    let name = lua.check_string(1).to_string();
    match std::env::var(&name) {
        Ok(val) => {
            lua.push_string(&val);
            1
        }
        Err(_) => {
            lua.push_nil();
            1
        }
    }
}

/// MultiServer.TransferPlayer(steam_id_64, target_server_id)
/// Requests the daemon to transfer a player to a different server.
/// Result arrives via the MultiServer_TransferResult hook.
#[lua_function]
unsafe fn transfer_player(lua: State) -> i32 {
    let steam_id_64 = lua.check_string(1).to_string();
    let target_server_id = lua.check_string(2).to_string();
    runtime::send_command(Command::TransferPlayer {
        steam_id_64,
        target_server_id,
    });
    0
}

/// MultiServer.GetRoutingRules()
/// Requests the current routing rules from the daemon.
/// Result arrives via the MultiServer_RoutingRules hook.
#[lua_function]
unsafe fn request_routing_rules(_lua: State) -> i32 {
    runtime::send_command(Command::GetRoutingRules);
    0
}

/// MultiServer.GetCachedRoutingRules() -> table
/// Returns the last received routing rules as a Lua table (synchronous).
#[lua_function]
unsafe fn get_cached_routing_rules(lua: State) -> i32 {
    let json = ROUTING_RULES_JSON.lock().unwrap().clone();
    if json.is_empty() {
        lua.new_table();
        return 1;
    }
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("JSONToTable"));
    lua.push_string(&json);
    lua.pcall_ignore(1, 1);
    1
}

/// MultiServer.GetProxyList() -> table
/// Returns the list of online proxies as a Lua table.
/// Format: `{ { proxy_id="eu-1", address="1.2.3.4:27015" }, ... }`
#[lua_function]
unsafe fn get_proxy_list(lua: State) -> i32 {
    let json = PROXY_LIST_JSON.lock().unwrap().clone();
    if json.is_empty() {
        lua.new_table();
        return 1;
    }
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("JSONToTable"));
    lua.push_string(&json);
    lua.pcall_ignore(1, 1);
    1
}

/// MultiServer.GetDirectConnectMessage() -> string
/// Returns the rejection message (with proxy addresses filled in) shown to
/// players who connect directly to a backend game server. Use this from the
/// `CheckPassword` Lua hook to point players at the available proxies.
#[lua_function]
unsafe fn get_direct_connect_message(lua: State) -> i32 {
    let proxies = PROXY_LIST.lock().unwrap().clone();
    let msg = crate::rejection_messages::render_direct_connect(&proxies);
    lua.push_string(&msg);
    1
}

/// MultiServer.SetRoutingRules(rules_table)
/// Pushes a full-replace set of routing rules to the daemon.
/// rules_table is an array of {steam_id_64, target_server_id, priority?, ttl_seconds?}.
#[lua_function]
unsafe fn set_routing_rules(lua: State) -> i32 {
    // Serialize the Lua table to JSON via util.TableToJSON
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("TableToJSON"));
    lua.push_value(1);
    lua.pcall_ignore(1, 1);
    let json = lua.get_string(-1)
        .map(|s| s.to_string())
        .unwrap_or_else(|| "[]".to_string());
    lua.pop(); // pop result
    lua.pop(); // pop util table

    let rules: Vec<runtime::RoutingRuleEntry> =
        serde_json::from_str(&json).unwrap_or_default();

    runtime::send_command(Command::SetRoutingRules { rules });
    0
}

struct ServerInfo {
    server_address: String,
    hostname: String,
    map: String,
    gamemode: String,
    max_players: i32,
}

/// Pull server info (IP/hostname/map/gamemode/max players) directly from
/// gmod globals so the Lua side does not have to plumb them through.
unsafe fn read_server_info(lua: State) -> ServerInfo {
    ServerInfo {
        server_address: call_global_string(lua, "game", "GetIPAddress"),
        hostname: call_bare_global_string(lua, "GetHostName"),
        map: call_global_string(lua, "game", "GetMap"),
        gamemode: call_global_string(lua, "engine", "ActiveGamemode"),
        max_players: call_global_int(lua, "game", "MaxPlayers"),
    }
}

/// Calls `<lib>.<func>()` and returns the resulting string (empty on failure).
unsafe fn call_global_string(lua: State, lib: &str, func: &str) -> String {
    let lib_c = std::ffi::CString::new(lib).unwrap();
    let fn_c = std::ffi::CString::new(func).unwrap();
    lua.get_global(lib_c.as_ptr());
    lua.get_field(-1, fn_c.as_ptr());
    lua.pcall_ignore(0, 1);
    let s = lua.get_string(-1).map(|s| s.to_string()).unwrap_or_default();
    lua.pop(); // result
    lua.pop(); // lib
    s
}

/// Calls `<lib>.<func>()` and returns the resulting integer (0 on failure).
unsafe fn call_global_int(lua: State, lib: &str, func: &str) -> i32 {
    let lib_c = std::ffi::CString::new(lib).unwrap();
    let fn_c = std::ffi::CString::new(func).unwrap();
    lua.get_global(lib_c.as_ptr());
    lua.get_field(-1, fn_c.as_ptr());
    lua.pcall_ignore(0, 1);
    let n = lua.to_integer(-1) as i32;
    lua.pop(); // result
    lua.pop(); // lib
    n
}

/// Calls a top-level global function `<func>()` and returns the resulting string.
unsafe fn call_bare_global_string(lua: State, func: &str) -> String {
    let fn_c = std::ffi::CString::new(func).unwrap();
    lua.get_global(fn_c.as_ptr());
    lua.pcall_ignore(0, 1);
    let s = lua.get_string(-1).map(|s| s.to_string()).unwrap_or_default();
    lua.pop();
    s
}

/// Read `sv_password` from `garrysmod/cfg/server.cfg`.
///
/// `GetConVar("sv_password")` is blocked server-side in GMod Lua, so we parse
/// the cfg file directly.  Returns an empty string if the file is unreadable or
/// the convar is not set.
fn read_sv_password() -> String {
    let Ok(contents) = std::fs::read_to_string("garrysmod/cfg/server.cfg") else {
        return String::new();
    };
    for line in contents.lines() {
        let line = line.trim();
        // Match: sv_password "value"  or  sv_password value
        if let Some(rest) = line.strip_prefix("sv_password") {
            let value = rest.trim().trim_matches('"');
            return value.to_string();
        }
    }
    String::new()
}

pub unsafe fn register(lua: State) {
    lua.new_table();

    lua.push_function(connect);
    lua.set_field(-2, lua_string!("Connect"));

    lua.push_function(disconnect);
    lua.set_field(-2, lua_string!("Disconnect"));

    lua.push_function(send_event);
    lua.set_field(-2, lua_string!("SendEvent"));

    lua.push_function(get_server_list);
    lua.set_field(-2, lua_string!("GetServerList"));

    lua.push_function(get_network_players);
    lua.set_field(-2, lua_string!("GetNetworkPlayers"));

    lua.push_function(request_network_players);
    lua.set_field(-2, lua_string!("RequestNetworkPlayers"));

    lua.push_function(get_connected_servers);
    lua.set_field(-2, lua_string!("GetConnectedServers"));

    lua.push_function(get_player_real_ip);
    lua.set_field(-2, lua_string!("GetPlayerRealIP"));

    lua.push_function(get_env);
    lua.set_field(-2, lua_string!("GetEnv"));

    lua.push_function(transfer_player);
    lua.set_field(-2, lua_string!("TransferPlayer"));

    lua.push_function(request_routing_rules);
    lua.set_field(-2, lua_string!("RequestRoutingRules"));

    lua.push_function(get_cached_routing_rules);
    lua.set_field(-2, lua_string!("GetCachedRoutingRules"));

    lua.push_function(set_routing_rules);
    lua.set_field(-2, lua_string!("SetRoutingRules"));

    lua.push_function(get_proxy_list);
    lua.set_field(-2, lua_string!("GetProxyList"));

    lua.push_function(get_direct_connect_message);
    lua.set_field(-2, lua_string!("GetDirectConnectMessage"));

    lua.set_global(lua_string!("MultiServer"));

    lua.get_global(lua_string!("hook"));
    lua.get_field(-1, lua_string!("Add"));
    lua.push_string("Think");
    lua.push_string("MultiServer_PollResponses");
    lua.push_function(think);
    lua.pcall_ignore(3, 0);
    lua.pop(); // pop hook table
}

pub unsafe fn unregister(lua: State) {
    lua.get_global(lua_string!("hook"));
    lua.get_field(-1, lua_string!("Remove"));
    lua.push_string("Think");
    lua.push_string("MultiServer_PollResponses");
    lua.pcall_ignore(2, 0);
    lua.pop();
}
