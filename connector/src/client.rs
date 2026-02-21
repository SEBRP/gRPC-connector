use crossbeam_channel::Sender;
use std::collections::VecDeque;
use std::sync::{Arc, atomic::{AtomicBool, AtomicI32, Ordering}};
use tokio::task::JoinHandle;
use tonic::transport::Channel;

use crate::proto::{
    multi_server_service_client::MultiServerServiceClient,
    RegisterRequest, SendEventRequest, ServerInfo,
    SubscribeRequest, UnregisterRequest, HeartbeatRequest,
    ServerListRequest,
};
use crate::runtime::{Response, ServerEntry};

// ─── Offline queue ──────────────────────────────────────

/// Maximum number of messages buffered while the connection is down.
/// Once full, new messages are dropped and an error response is emitted.
const MAX_QUEUE_SIZE: usize = 256;

/// An outbound message that could not be delivered while offline.
#[derive(Debug)]
enum QueuedMessage {
    SendEvent { hook_name: String, args_json: String },
    GetServerList,
}

/// Parameters needed to re-establish a dropped connection.
struct ConnectParams {
    address: String,
    server_id: String,
    display_name: String,
    map: String,
    gamemode: String,
    max_players: i32,
    ca_cert_path: String,
    cert_path: String,
    key_path: String,
    tls_server_name: String,
}

/// Holds the gRPC connection state on the background thread.
pub struct ClientState {
    resp_tx: Sender<Response>,
    client: Option<MultiServerServiceClient<Channel>>,
    session_id: Option<String>,
    server_info: Option<ServerInfo>,
    subscribe_handle: Option<JoinHandle<()>>,
    heartbeat_handle: Option<JoinHandle<()>>,
    last_connect_params: Option<ConnectParams>,
    /// Set to `true` for the duration of a live connection. Tasks do a CAS
    /// (true → false) to claim the right to fire exactly one reconnect signal.
    alive: Arc<AtomicBool>,
    /// Live player count shared with the heartbeat task so it always sends the
    /// current value rather than the snapshot captured at connect time.
    player_count: Arc<AtomicI32>,
    /// Messages buffered while the connection is down, drained on reconnect.
    offline_queue: VecDeque<QueuedMessage>,
    /// Latest player-count update received while offline; applied on reconnect.
    pending_player_count: Option<i32>,
}

impl ClientState {
    pub fn new(resp_tx: Sender<Response>) -> Self {
        Self {
            resp_tx,
            client: None,
            session_id: None,
            server_info: None,
            subscribe_handle: None,
            heartbeat_handle: None,
            last_connect_params: None,
            alive: Arc::new(AtomicBool::new(false)),
            player_count: Arc::new(AtomicI32::new(0)),
            offline_queue: VecDeque::new(),
            pending_player_count: None,
        }
    }

    // ── Connect + Register + Subscribe ──────────────────

    pub async fn connect(
        &mut self,
        address: String,
        server_id: String,
        display_name: String,
        map: String,
        gamemode: String,
        max_players: i32,
        ca_cert_path: String,
        cert_path: String,
        key_path: String,
        tls_server_name: String,
    ) -> bool {
        // Store parameters for auto-reconnect
        self.last_connect_params = Some(ConnectParams {
            address: address.clone(),
            server_id: server_id.clone(),
            display_name: display_name.clone(),
            map: map.clone(),
            gamemode: gamemode.clone(),
            max_players,
            ca_cert_path: ca_cert_path.clone(),
            cert_path: cert_path.clone(),
            key_path: key_path.clone(),
            tls_server_name: tls_server_name.clone(),
        });
        // Each call to connect() gets a fresh alive flag; tasks hold a clone
        // and do a CAS to fire exactly one Reconnect signal.
        let alive = Arc::new(AtomicBool::new(true));
        self.alive = alive.clone();

        // Build the endpoint URL — always HTTPS for TLS
        let url = if address.starts_with("https") {
            address.clone()
        } else {
            format!("https://{}", address)
        };

        // Load TLS materials from disk
        let ca_pem = match std::fs::read(&ca_cert_path) {
            Ok(b) => b,
            Err(e) => {
                println!("[MultiServer] Failed to read CA cert '{}': {e}", ca_cert_path);
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("CA cert read error: {e}"),
                });
                return false;
            }
        };
        let cert_pem = match std::fs::read(&cert_path) {
            Ok(b) => b,
            Err(e) => {
                println!("[MultiServer] Failed to read client cert '{}': {e}", cert_path);
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("client cert read error: {e}"),
                });
                return false;
            }
        };
        let key_pem = match std::fs::read(&key_path) {
            Ok(b) => b,
            Err(e) => {
                println!("[MultiServer] Failed to read client key '{}': {e}", key_path);
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("client key read error: {e}"),
                });
                return false;
            }
        };

        let tls_config = tonic::transport::ClientTlsConfig::new()
            .ca_certificate(tonic::transport::Certificate::from_pem(ca_pem))
            .identity(tonic::transport::Identity::from_pem(cert_pem, key_pem))
            .domain_name(tls_server_name.as_str());

        let endpoint = match Channel::from_shared(url.clone())
            .expect("invalid URI")
            .tls_config(tls_config)
        {
            Ok(ep) => ep,
            Err(e) => {
                println!("[MultiServer] TLS config error: {e}");
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("TLS config error: {e}"),
                });
                return false;
            }
        };

        // Connect transport
        let channel = match endpoint.connect().await {
            Ok(ch) => ch,
            Err(e) => {
                println!("[MultiServer] Failed to reach daemon at {url}: {e}");
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("transport error: {e}"),
                });
                return false;
            }
        };

        let mut client = MultiServerServiceClient::new(channel);

        let info = ServerInfo {
            server_id: server_id.clone(),
            display_name,
            map,
            gamemode,
            player_count: 0,
            max_players,
        };

        // Register (identity verified via mTLS client certificate)
        let resp = match client
            .register(RegisterRequest {
                server_info: Some(info.clone()),
            })
            .await
        {
            Ok(r) => r.into_inner(),
            Err(e) => {
                println!("[MultiServer] Registration RPC failed: {e}");
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("register failed: {e}"),
                });
                return false;
            }
        };

        if !resp.success {
            println!("[MultiServer] Registration rejected by daemon: {}", resp.error_message);
            let _ = self.resp_tx.send(Response::ConnectError {
                error: format!("register rejected: {}", resp.error_message),
            });
            return false;
        }

        let session_id = resp.session_id.clone();

        // Start subscription stream
        let subscribe_handle = {
            let mut sub_client = client.clone();
            let sid = session_id.clone();
            let tx = self.resp_tx.clone();
            let alive_sub = alive.clone();

            tokio::spawn(async move {
                let stream_result = sub_client
                    .subscribe(SubscribeRequest {
                        session_id: sid,
                    })
                    .await;

                let mut stream = match stream_result {
                    Ok(r) => r.into_inner(),
                    Err(e) => {
                        let _ = tx.send(Response::Error {
                            context: "subscribe".into(),
                            message: e.to_string(),
                        });
                        if alive_sub.compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                            crate::runtime::send_command(crate::runtime::Command::Reconnect);
                        }
                        return;
                    }
                };

                loop {
                    match stream.message().await {
                        Ok(Some(event)) => {
                            // Internal daemon hook — fire the dedicated ServerList response path
                            if event.hook_name == "__MultiServer_ServerListUpdate" {
                                let _ = tx.send(Response::ServerList {
                                    servers: serde_json::from_str(&event.args_json)
                                        .unwrap_or_default(),
                                });
                            } else if event.hook_name == "__MultiServer_NetworkCount" {
                                let total = event.args_json.parse::<i32>().unwrap_or(0);
                                let _ = tx.send(Response::NetworkCount { total });
                            } else {
                                let _ = tx.send(Response::EventReceived {
                                    source_server_id: event.source_server_id,
                                    hook_name: event.hook_name,
                                    args_json: event.args_json,
                                });
                            }
                        }
                        Ok(None) => break, // stream closed
                        Err(e) => {
                            let _ = tx.send(Response::Error {
                                context: "subscribe_stream".into(),
                                message: e.to_string(),
                            });
                            break;
                        }
                    }
                }
                // Stream ended — trigger reconnect (CAS ensures only one signal per connection)
                if alive_sub.compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    crate::runtime::send_command(crate::runtime::Command::Reconnect);
                }
            })
        };

        // Start heartbeat loop
        let heartbeat_handle = {
            let mut hb_client = client.clone();
            let sid = session_id.clone();
            let hb_info = info.clone();
            let tx = self.resp_tx.clone();
            let alive_hb = alive.clone();
            let pc = self.player_count.clone();

            tokio::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
                loop {
                    interval.tick().await;
                    let mut current_info = hb_info.clone();
                    current_info.player_count = pc.load(Ordering::Relaxed);
                    let result = hb_client
                        .heartbeat(HeartbeatRequest {
                            session_id: sid.clone(),
                            server_info: Some(current_info),
                        })
                        .await;

                    if let Err(e) = result {
                        // Only report + trigger reconnect if we are the first to detect the drop.
                        // If the subscribe stream already claimed the CAS, exit silently to avoid
                        // flooding the console with duplicate error messages.
                        if alive_hb.compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                            let _ = tx.send(Response::Error {
                                context: "heartbeat".into(),
                                message: e.to_string(),
                            });
                            crate::runtime::send_command(crate::runtime::Command::Reconnect);
                        }
                        break;
                    }
                }
            })
        };

        // Store state
        self.client = Some(client);
        self.session_id = Some(session_id.clone());
        self.server_info = Some(info);
        self.subscribe_handle = Some(subscribe_handle);
        self.heartbeat_handle = Some(heartbeat_handle);

        // Apply any player-count update that arrived while we were offline.
        if let Some(count) = self.pending_player_count.take() {
            if let Some(info) = &mut self.server_info {
                info.player_count = count;
            }
        }

        let _ = self.resp_tx.send(Response::Connected { session_id });

        // Flush messages queued while the connection was down.
        self.flush_queue().await;

        true
    }

    // ── Disconnect ──────────────────────────────────────

    pub async fn disconnect(&mut self) {
        // Prevent background tasks from triggering a reconnect
        self.alive.store(false, Ordering::SeqCst);
        self.last_connect_params = None;

        if let (Some(client), Some(session_id)) = (&mut self.client, &self.session_id) {
            let _ = client
                .unregister(UnregisterRequest {
                    session_id: session_id.clone(),
                })
                .await;
        }

        // Abort background tasks
        if let Some(handle) = self.subscribe_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.heartbeat_handle.take() {
            handle.abort();
        }

        self.client = None;
        self.session_id = None;
        self.server_info = None;

        let _ = self.resp_tx.send(Response::Disconnected);
    }

    // ── SendEvent ───────────────────────────────────────

    pub async fn send_event(&mut self, hook_name: String, args_json: String) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                // Not connected — buffer for later delivery.
                if self.offline_queue.len() < MAX_QUEUE_SIZE {
                    self.offline_queue.push_back(QueuedMessage::SendEvent { hook_name, args_json });
                } else {
                    let _ = self.resp_tx.send(Response::Error {
                        context: "send_event".into(),
                        message: "offline queue full — event dropped".into(),
                    });
                }
                return;
            }
        };

        if let Err(e) = client
            .send_event(SendEventRequest {
                session_id,
                hook_name,
                args_json,
            })
            .await
        {
            let _ = self.resp_tx.send(Response::Error {
                context: "send_event".into(),
                message: e.to_string(),
            });
        }
    }

    // ── UpdatePlayerCount ───────────────────────────────

    pub async fn update_player_count(&mut self, player_count: i32) {
        // Always update the shared atomic so the heartbeat task picks it up.
        self.player_count.store(player_count, Ordering::Relaxed);
        match &mut self.server_info {
            Some(info) => info.player_count = player_count,
            // Not connected — remember the latest count; applied on reconnect.
            None => self.pending_player_count = Some(player_count),
        }
    }

    // ── GetServerList ───────────────────────────────────

    pub async fn get_server_list(&mut self) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                // Not connected — buffer for later delivery.
                if self.offline_queue.len() < MAX_QUEUE_SIZE {
                    self.offline_queue.push_back(QueuedMessage::GetServerList);
                }
                return;
            }
        };

        match client
            .get_server_list(ServerListRequest { session_id })
            .await
        {
            Ok(resp) => {
                let servers = resp
                    .into_inner()
                    .servers
                    .into_iter()
                    .map(|s| ServerEntry {
                        server_id: s.server_id,
                        display_name: s.display_name,
                        map: s.map,
                        gamemode: s.gamemode,
                        player_count: s.player_count,
                        max_players: s.max_players,
                    })
                    .collect();
                let _ = self.resp_tx.send(Response::ServerList { servers });
            }
            Err(e) => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "get_server_list".into(),
                    message: e.to_string(),
                });
            }
        }
    }

    // ── Offline queue ────────────────────────────────────

    /// Drains the offline queue and re-sends every buffered message.
    /// Called automatically after a successful (re-)connect.
    async fn flush_queue(&mut self) {
        let queue = std::mem::take(&mut self.offline_queue);
        let total = queue.len();
        if total == 0 {
            return;
        }
        println!("[MultiServer] Flushing {} queued message(s) after reconnect...", total);
        for msg in queue {
            match msg {
                QueuedMessage::SendEvent { hook_name, args_json } => {
                    self.send_event(hook_name, args_json).await;
                }
                QueuedMessage::GetServerList => {
                    self.get_server_list().await;
                }
            }
        }
        println!("[MultiServer] Queue flush complete.");
    }

    // ── Auto-reconnect ──────────────────────────────────

    pub fn has_connect_params(&self) -> bool {
        self.last_connect_params.is_some()
    }

    /// Re-establish the connection using the stored parameters.
    /// Called by the worker loop after the 15-second reconnect cooldown.
    pub async fn reconnect(&mut self) -> bool {
        if let Some(params) = self.last_connect_params.take() {
            // Abort any lingering handles before opening a new connection
            if let Some(h) = self.subscribe_handle.take() { h.abort(); }
            if let Some(h) = self.heartbeat_handle.take() { h.abort(); }
            self.client = None;
            self.session_id = None;
            self.connect(
                params.address,
                params.server_id,
                params.display_name,
                params.map,
                params.gamemode,
                params.max_players,
                params.ca_cert_path,
                params.cert_path,
                params.key_path,
                params.tls_server_name,
            )
            .await
        } else {
            false
        }
    }
}
