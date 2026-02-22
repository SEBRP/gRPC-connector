use crossbeam_channel::{Receiver, Sender};
use std::sync::OnceLock;
use std::thread;
use tokio::runtime::Runtime;

use crate::client;
use crate::output;

// ─── Command / Response types ────────────────────────────

/// Commands sent from Lua (main thread) → background tokio thread.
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
    UpdatePlayerCount {
        player_count: i32,
    },
    GetServerList,
    /// Internal: fired by health-check tasks when the connection is lost.
    Reconnect,
}

/// Responses sent from background tokio thread → Lua (main thread).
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
    NetworkCount {
        total: i32,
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

// ─── Global channels ────────────────────────────────────

static CMD_TX: OnceLock<Sender<Command>> = OnceLock::new();
static RESP_RX: OnceLock<Receiver<Response>> = OnceLock::new();
static RESP_TX: OnceLock<Sender<Response>> = OnceLock::new();

/// Send a command from the Lua thread to the background worker.
pub fn send_command(cmd: Command) -> bool {
    if let Some(tx) = CMD_TX.get() {
        tx.send(cmd).is_ok()
    } else {
        false
    }
}

/// Drain all pending responses (called from the main Lua thread).
pub fn drain_responses() -> Vec<Response> {
    if let Some(rx) = RESP_RX.get() {
        rx.try_iter().collect()
    } else {
        Vec::new()
    }
}

// ─── Background worker ──────────────────────────────────

/// Start the background tokio runtime thread. Call once from gmod13_open.
pub fn start() {
    let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<Command>();
    let (resp_tx, resp_rx) = crossbeam_channel::unbounded::<Response>();

    CMD_TX.set(cmd_tx).expect("runtime already started");
    RESP_RX.set(resp_rx).expect("runtime already started");
    RESP_TX.set(resp_tx.clone()).expect("runtime already started");

    thread::Builder::new()
        .name("multiserver-grpc".into())
        .spawn(move || {
            let rt = Runtime::new().expect("failed to create tokio runtime");
            rt.block_on(worker_loop(cmd_rx, resp_tx));
        })
        .expect("failed to spawn gRPC thread");
}

/// The main async loop running on the background thread.
async fn worker_loop(cmd_rx: Receiver<Command>, resp_tx: Sender<Response>) {
    let mut state = client::ClientState::new(resp_tx.clone());

    loop {
        // Use recv (blocking) — this thread has nothing else to do when idle.
        let cmd = match cmd_rx.recv() {
            Ok(cmd) => cmd,
            Err(_) => break, // channel closed → shut down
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
                    // connect() already printed the specific error; schedule a retry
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
            Command::UpdatePlayerCount { player_count } => {
                state.update_player_count(player_count).await;
            }
            Command::GetServerList => {
                state.get_server_list().await;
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
                        // Still unreachable — queue another attempt
                        send_command(Command::Reconnect);
                    }
                }
            }
        }
    }
}
