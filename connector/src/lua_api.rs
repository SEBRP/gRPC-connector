use std::sync::{LazyLock, Mutex};
use gmod::lua::State;
use crate::runtime::{self, Command, Response};

static LAST_PLAYER_SIDS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static NETWORK_PLAYERS_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
static SERVER_LIST_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

#[lua_function]
unsafe fn connect(lua: State) -> i32 {
    let address        = lua.check_string(1).to_string();
    let server_id      = lua.check_string(2).to_string();
    let server_address = lua.check_string(3).to_string();
    let hostname       = lua.check_string(4).to_string();
    let map            = lua.check_string(5).to_string();
    let gamemode       = lua.check_string(6).to_string();
    let max_players    = lua.check_integer(7) as i32;

    lua.check_table(8);
    let tls_idx = 8;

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
            Response::Error { context, message } => {
                crate::output::error(&context, &message);
            }
        }
    }

    0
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

    lua.push_function(get_env);
    lua.set_field(-2, lua_string!("GetEnv"));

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
