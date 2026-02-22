use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{LazyLock, Mutex};
use gmod::lua::State;
use crate::runtime::{self, Command, Response};

static LAST_PLAYER_COUNT: AtomicI32 = AtomicI32::new(-1);
/// Last network-wide player count broadcast by the daemon.
static NETWORK_COUNT: AtomicI32 = AtomicI32::new(0);
/// Cached JSON of the last server list broadcast (UTF-8, serde_json array).
static SERVER_LIST_JSON: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

// ─── Lua function: MultiServer.Connect(address, server_id, server_address, hostname, map, gamemode, max_players, tls) ───

#[lua_function]
unsafe fn connect(lua: State) -> i32 {
    let address        = lua.check_string(1).to_string();
    let server_id      = lua.check_string(2).to_string();
    let server_address = lua.check_string(3).to_string();
    let hostname       = lua.check_string(4).to_string();
    let map            = lua.check_string(5).to_string();
    let gamemode       = lua.check_string(6).to_string();
    let max_players    = lua.check_integer(7) as i32;

    // arg 8: TLS config table  { ca_cert, cert, key, server_name }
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

// ─── Lua function: MultiServer.Disconnect() ──────────────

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
    // Serialise the args table (index 2) to a JSON string via util.TableToJSON
    lua.get_global(lua_string!("util"));
    lua.get_field(-1, lua_string!("TableToJSON"));
    lua.push_value(2); // push args table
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

// ─── Lua function: MultiServer.UpdatePlayerCount(count) ──

#[lua_function]
unsafe fn update_player_count(lua: State) -> i32 {
    let player_count = lua.check_integer(1) as i32;

    runtime::send_command(Command::UpdatePlayerCount { player_count });

    0
}

// ─── Lua function: MultiServer.GetServerList() ──────────

#[lua_function]
unsafe fn get_server_list(_lua: State) -> i32 {
    runtime::send_command(Command::GetServerList);
    0
}

// ─── Lua function: MultiServer.GetNetworkCount() ─────
/// Returns the last network-wide player total broadcast by the daemon.
#[lua_function]
unsafe fn get_network_count(lua: State) -> i32 {
    lua.push_integer(NETWORK_COUNT.load(Ordering::Relaxed) as isize);
    1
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

// ─── Think hook: polls responses and fires Lua hooks ─────

#[lua_function]
unsafe fn think(lua: State) -> i32 {
    // ── Sync player count ─────────────────────────────────
    lua.get_global(lua_string!("player"));
    lua.get_field(-1, lua_string!("GetCount"));
    lua.pcall_ignore(0, 1);
    let count = lua.to_integer(-1) as i32;
    lua.pop(); // result
    lua.pop(); // player table
    if count != LAST_PLAYER_COUNT.load(Ordering::Relaxed) {
        LAST_PLAYER_COUNT.store(count, Ordering::Relaxed);
        runtime::send_command(Command::UpdatePlayerCount { player_count: count });
    }

    // ── Drain responses ─────────────────────────────────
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
            Response::NetworkCount { total } => {
                NETWORK_COUNT.store(total, Ordering::Relaxed);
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

// ─── Registration ────────────────────────────────────────

/// Register all Lua functions. Called from gmod13_open.
pub unsafe fn register(lua: State) {
    // Create the MultiServer global table
    lua.new_table();

    lua.push_function(connect);
    lua.set_field(-2, lua_string!("Connect"));

    lua.push_function(disconnect);
    lua.set_field(-2, lua_string!("Disconnect"));

    lua.push_function(send_event);
    lua.set_field(-2, lua_string!("SendEvent"));

    lua.push_function(update_player_count);
    lua.set_field(-2, lua_string!("UpdatePlayerCount"));

    lua.push_function(get_server_list);
    lua.set_field(-2, lua_string!("GetServerList"));

    lua.push_function(get_network_count);
    lua.set_field(-2, lua_string!("GetNetworkCount"));

    lua.push_function(get_connected_servers);
    lua.set_field(-2, lua_string!("GetConnectedServers"));

    lua.set_global(lua_string!("MultiServer"));

    // Register a Think hook to poll for responses each tick
    lua.get_global(lua_string!("hook"));
    lua.get_field(-1, lua_string!("Add"));
    lua.push_string("Think");
    lua.push_string("MultiServer_PollResponses");
    lua.push_function(think);
    lua.pcall_ignore(3, 0);
    lua.pop(); // pop hook table
}

/// Unregister Lua functions. Called from gmod13_close.
pub unsafe fn unregister(lua: State) {
    // Remove the Think hook
    lua.get_global(lua_string!("hook"));
    lua.get_field(-1, lua_string!("Remove"));
    lua.push_string("Think");
    lua.push_string("MultiServer_PollResponses");
    lua.pcall_ignore(2, 0);
    lua.pop();
}
