use crossbeam_channel::{Receiver, Sender};
// use std::sync::OnceLock; // Removed, replaced by Mutex
use std::thread;
use tokio::runtime::Runtime;

use crate::client;
use crate::output;

#[derive(Debug)]
pub enum Command {
    Connect {
        address: String,
        server_id: String,
        server_address: String,
        hostname: String,
        map: String,
        gamemode: String,
        max_players: i32,
        ca_cert_path: String,
        cert_path: String,
        key_path: String,
        tls_server_name: String,
    },
    Disconnect,
    SendEvent {
        hook_name: String,
        args_json: String,
    },
    UpdatePlayers {
        sids: Vec<String>,
    },
    GetServerList,
    GetNetworkPlayers,
    UpdateServerInfo {
        bot_count: i32,
        password: String,
    },
    TransferPlayer {
        steam_id_64: String,
        target_server_id: String,
    },
    GetRoutingRules,
    SetRoutingRules {
        rules: Vec<RoutingRuleEntry>,
    },
    Reconnect,
}

/// A single routing rule for the `SetRoutingRules` / `GetRoutingRules` commands.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RoutingRuleEntry {
    pub steam_id_64: String,
    pub target_server_id: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub ttl_seconds: i64,
}

#[derive(Debug, Clone)]
pub enum Response {
    Connected {
        session_id: String,
    },
    ConnectError {
        error: String,
    },
    Disconnected,
    EventReceived {
        source_server_id: String,
        hook_name: String,
        args_json: String,
    },
    ServerList {
        servers: Vec<ServerEntry>,
    },
    NetworkPlayers {
        entries: Vec<NetworkPlayersEntry>,
    },
    RoutingRules {
        rules: Vec<RoutingRuleEntry>,
    },
    ProxyList {
        proxies: Vec<ProxyEntry>,
    },
    TransferResult {
        accepted: bool,
        error: String,
    },
    Error {
        context: String,
        message: String,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ServerEntry {
    pub server_id: String,
    pub server_address: String,
    pub hostname: String,
    pub map: String,
    pub gamemode: String,
    pub player_count: i32,
    pub max_players: i32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NetworkPlayersEntry {
    pub server_id: String,
    pub steam_ids: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProxyEntry {
    pub proxy_id: String,
    pub address: String,
}

use std::sync::Mutex;
static CMD_TX: Mutex<Option<Sender<Command>>> = Mutex::new(None);
static RESP_RX: Mutex<Option<Receiver<Response>>> = Mutex::new(None);
static RESP_TX: Mutex<Option<Sender<Response>>> = Mutex::new(None);

pub fn send_command(cmd: Command) -> bool {
    if let Some(tx) = CMD_TX.lock().unwrap().as_ref() {
        tx.send(cmd).is_ok()
    } else {
        false
    }
}

pub fn drain_responses() -> Vec<Response> {
    if let Some(rx) = RESP_RX.lock().unwrap().as_ref() {
        rx.try_iter().collect()
    } else {
        Vec::new()
    }
}

pub fn start() {
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<Command>();
    let (resp_tx, resp_rx) = crossbeam_channel::unbounded::<Response>();

    *CMD_TX.lock().unwrap() = Some(cmd_tx);
    *RESP_RX.lock().unwrap() = Some(resp_rx);
    *RESP_TX.lock().unwrap() = Some(resp_tx.clone());

    thread::Builder::new()
        .name("multiserver-grpc".into())
        .spawn(move || {
            let rt = Runtime::new().expect("failed to create tokio runtime");
            rt.block_on(worker_loop(cmd_rx, resp_tx));
        })
        .expect("failed to spawn gRPC thread");
}

async fn worker_loop(cmd_rx: Receiver<Command>, resp_tx: Sender<Response>) {
    let mut state = client::ClientState::new(resp_tx.clone());

    loop {
        let cmd = match cmd_rx.recv() {
            Ok(cmd) => cmd,
            Err(_) => break,
        };

        match cmd {
            Command::Connect {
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
            } => {
                output::info(&format!("Connecting to daemon at {address}..."));
                let ok = state
                    .connect(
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
                    )
                    .await;
                if ok {
                    output::info("Connected successfully.");
                } else {
                    send_command(Command::Reconnect);
                }
            }
            Command::Disconnect => {
                state.disconnect().await;
            }
            Command::SendEvent {
                hook_name,
                args_json,
            } => {
                state.send_event(hook_name, args_json).await;
            }
            Command::UpdatePlayers { sids } => {
                state.update_players(sids).await;
            }
            Command::GetServerList => {
                state.get_server_list().await;
            }
            Command::GetNetworkPlayers => {
                state.get_network_players().await;
            }
            Command::UpdateServerInfo { bot_count, password } => {
                state.update_server_info(bot_count, password);
            }
            Command::TransferPlayer {
                steam_id_64,
                target_server_id,
            } => {
                state
                    .request_player_transfer(steam_id_64, target_server_id)
                    .await;
            }
            Command::GetRoutingRules => {
                state.get_routing_rules().await;
            }
            Command::SetRoutingRules { rules } => {
                state.set_routing_rules(rules).await;
            }
            Command::Reconnect => {
                if state.has_connect_params() {
                    output::info("Connection lost — retrying in 15 seconds...");
                    let _ = resp_tx.send(Response::Error {
                        context: "health_check".into(),
                        message: "Connection lost — reconnecting in 15 seconds".into(),
                    });
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    output::info("Attempting to reconnect...");
                    if state.reconnect().await {
                        output::info("Reconnect successful.");
                    } else {
                        send_command(Command::Reconnect);
                    }
                }
            }
        }
    }
}
