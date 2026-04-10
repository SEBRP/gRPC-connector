use crossbeam_channel::Sender;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}};
use tokio::task::JoinHandle;
use tonic::transport::Channel;

use crate::output;
use crate::proto::{
    multi_server_service_client::MultiServerServiceClient,
    GameRoutingRule, GetRoutingRulesRequest,
    PlayerTransferRequest, RegisterRequest, SendEventRequest, ServerInfo,
    SetRoutingRulesRequest, SubscribeRequest, UnregisterRequest, HeartbeatRequest,
    ServerListRequest, NetworkPlayersRequest,
};
use crate::real_ip;
use crate::runtime::{Response, RoutingRuleEntry, ServerEntry, NetworkPlayersEntry};

const MAX_OFFLINE_QUEUE_SIZE: usize = 256;

#[derive(Debug)]
enum QueuedMessage {
    SendEvent { hook_name: String, args_json: String },
    GetServerList,
    GetNetworkPlayers,
}

struct ConnectParams {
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
}

/// Dynamic server info updated from Lua (bot count, password).
#[derive(Debug, Clone, Default)]
struct DynamicServerInfo {
    bot_count: i32,
    password: String,
}

pub struct ClientState {
    resp_tx: Sender<Response>,
    client: Option<MultiServerServiceClient<Channel>>,
    session_id: Option<String>,
    server_info: Option<ServerInfo>,
    subscribe_handle: Option<JoinHandle<()>>,
    heartbeat_handle: Option<JoinHandle<()>>,
    last_connect_params: Option<ConnectParams>,

    alive: Arc<AtomicBool>,

    player_sids: Arc<Mutex<Vec<String>>>,
    dynamic_info: Arc<Mutex<DynamicServerInfo>>,
    offline_queue: VecDeque<QueuedMessage>,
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
            player_sids: Arc::new(Mutex::new(Vec::new())),
            dynamic_info: Arc::new(Mutex::new(DynamicServerInfo::default())),
            offline_queue: VecDeque::new(),
        }
    }

    pub async fn connect(
        &mut self,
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
    ) -> bool {
        self.last_connect_params = Some(ConnectParams {
            address: address.clone(),
            server_id: server_id.clone(),
            server_address: server_address.clone(),
            hostname: hostname.clone(),
            map: map.clone(),
            gamemode: gamemode.clone(),
            max_players,
            ca_cert_path: ca_cert_path.clone(),
            cert_path: cert_path.clone(),
            key_path: key_path.clone(),
            tls_server_name: tls_server_name.clone(),
        });

        let alive = Arc::new(AtomicBool::new(true));
        self.alive = alive.clone();

        let url = if address.starts_with("https") {
            address.clone()
        } else {
            format!("https://{}", address)
        };

        let ca_pem = match std::fs::read(&ca_cert_path) {
            Ok(b) => b,
            Err(e) => {
                output::connect_error(&format!("Failed to read CA cert '{ca_cert_path}': {e}"));
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("CA cert read error: {e}"),
                });
                return false;
            }
        };
        let cert_pem = match std::fs::read(&cert_path) {
            Ok(b) => b,
            Err(e) => {
                output::connect_error(&format!("Failed to read client cert '{cert_path}': {e}"));
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("client cert read error: {e}"),
                });
                return false;
            }
        };
        let key_pem = match std::fs::read(&key_path) {
            Ok(b) => b,
            Err(e) => {
                output::connect_error(&format!("Failed to read client key '{key_path}': {e}"));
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
                output::connect_error(&format!("TLS config error: {e}"));
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("TLS config error: {e}"),
                });
                return false;
            }
        };

        let channel = match endpoint.connect().await {
            Ok(ch) => ch,
            Err(e) => {
                output::connect_error(&format!("Failed to reach daemon at {url}: {e}"));
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("transport error: {e}"),
                });
                return false;
            }
        };

        let mut client = MultiServerServiceClient::new(channel);

        let info = ServerInfo {
            server_id: server_id.clone(),
            server_address: server_address.clone(),
            hostname: hostname.clone(),
            map,
            gamemode,
            player_count: 0,
            max_players,
            bot_count: 0,
            password: String::new(),
        };

        let resp = match client
            .register(RegisterRequest {
                server_info: Some(info.clone()),
            })
            .await
        {
            Ok(r) => r.into_inner(),
            Err(e) => {
                output::connect_error(&format!("Registration RPC failed: {e}"));
                let _ = self.resp_tx.send(Response::ConnectError {
                    error: format!("register failed: {e}"),
                });
                return false;
            }
        };

        if !resp.success {
            output::connect_error(&format!("Registration rejected by daemon: {}", resp.error_message));
            let _ = self.resp_tx.send(Response::ConnectError {
                error: format!("register rejected: {}", resp.error_message),
            });
            return false;
        }

        let session_id = resp.session_id.clone();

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
                            // Internal daemon hooks
                            if event.hook_name == "__MultiServer_ServerListUpdate" {
                                let _ = tx.send(Response::ServerList {
                                    servers: serde_json::from_str(&event.args_json)
                                        .unwrap_or_default(),
                                });
                            } else if event.hook_name == "__MultiServer_NetworkPlayers" {
                                let entries: Vec<NetworkPlayersEntry> =
                                    serde_json::from_str(&event.args_json).unwrap_or_default();
                                let _ = tx.send(Response::NetworkPlayers { entries });
                            } else if event.hook_name == "__MultiServer_ProxyList" {
                                let proxies: Vec<crate::runtime::ProxyEntry> =
                                    serde_json::from_str(&event.args_json).unwrap_or_default();
                                let _ = tx.send(Response::ProxyList { proxies });
                            } else if event.hook_name == "__MultiServer_ClientRealIP" {
                                // args_json: ["<steam_id_64>", "<client_ip:port>"]
                                if let Ok(args) = serde_json::from_str::<Vec<String>>(&event.args_json) {
                                    if args.len() >= 2 {
                                        real_ip::set(&args[0], &args[1]);
                                    }
                                }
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

                if alive_sub.compare_exchange(true, false, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    crate::runtime::send_command(crate::runtime::Command::Reconnect);
                }
            })
        };


        let heartbeat_handle = {
            let mut hb_client = client.clone();
            let sid = session_id.clone();
            let hb_info = info.clone();
            let tx = self.resp_tx.clone();
            let alive_hb = alive.clone();
            let sids_arc = self.player_sids.clone();
            let dyn_arc = self.dynamic_info.clone();

            tokio::spawn(async move {
                let mut interval = tokio::time::interval(std::time::Duration::from_secs(15));
                let mut last_sent_sids: Vec<String> = Vec::new();

                loop {
                    interval.tick().await;

                    let current_sids = sids_arc.lock().unwrap().clone();
                    let players_updated = current_sids != last_sent_sids;
                    if players_updated {
                        last_sent_sids = current_sids.clone();
                    }

                    let dyn_info = dyn_arc.lock().unwrap().clone();
                    let mut current_info = hb_info.clone();
                    current_info.player_count = current_sids.len() as i32;
                    current_info.bot_count = dyn_info.bot_count;
                    current_info.password = dyn_info.password;

                    let result = hb_client
                        .heartbeat(HeartbeatRequest {
                            session_id: sid.clone(),
                            server_info: Some(current_info),
                            player_steam_ids: if players_updated { current_sids } else { Vec::new() },
                            players_updated,
                        })
                        .await;

                    if let Err(e) = result {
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

        self.client = Some(client);
        self.session_id = Some(session_id.clone());
        self.server_info = Some(info);
        self.subscribe_handle = Some(subscribe_handle);
        self.heartbeat_handle = Some(heartbeat_handle);

        let _ = self.resp_tx.send(Response::Connected { session_id });

        self.flush_queue().await;

        true
    }

    pub async fn disconnect(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        self.last_connect_params = None;

        if let (Some(client), Some(session_id)) = (&mut self.client, &self.session_id) {
            let _ = client
                .unregister(UnregisterRequest {
                    session_id: session_id.clone(),
                })
                .await;
        }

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

    pub async fn send_event(&mut self, hook_name: String, args_json: String) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                if self.offline_queue.len() < MAX_OFFLINE_QUEUE_SIZE {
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

    pub fn update_server_info(&mut self, bot_count: i32, password: String) {
        let mut info = self.dynamic_info.lock().unwrap();
        info.bot_count = bot_count;
        info.password = password;
    }

    pub async fn update_players(&mut self, sids: Vec<String>) {
        // Store for the heartbeat task (it holds an Arc clone).
        *self.player_sids.lock().unwrap() = sids.clone();
        match &mut self.server_info {
            Some(info) => info.player_count = sids.len() as i32,
            // Not connected — remember the latest list; applied on reconnect.
            None => {},
        }
    }

    // ── GetServerList ───────────────────────────────────

    pub async fn get_server_list(&mut self) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                if self.offline_queue.len() < MAX_OFFLINE_QUEUE_SIZE {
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
                        server_address: s.server_address,
                        hostname: s.hostname,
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

    pub async fn get_network_players(&mut self) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                if self.offline_queue.len() < MAX_OFFLINE_QUEUE_SIZE {
                    self.offline_queue.push_back(QueuedMessage::GetNetworkPlayers);
                }
                return;
            }
        };

        match client
            .get_network_players(NetworkPlayersRequest { session_id })
            .await
        {
            Ok(resp) => {
                let entries = resp
                    .into_inner()
                    .servers
                    .into_iter()
                    .map(|e| NetworkPlayersEntry {
                        server_id: e.server_id,
                        steam_ids: e.steam_ids,
                    })
                    .collect();
                let _ = self.resp_tx.send(Response::NetworkPlayers { entries });
            }
            Err(e) => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "get_network_players".into(),
                    message: e.to_string(),
                });
            }
        }
    }

    // ── RequestPlayerTransfer ───────────────────────────

    pub async fn request_player_transfer(
        &mut self,
        steam_id_64: String,
        target_server_id: String,
    ) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "transfer_player".into(),
                    message: "not connected".into(),
                });
                return;
            }
        };

        match client
            .request_player_transfer(PlayerTransferRequest {
                session_id,
                player_steam_id_64: steam_id_64,
                target_server_id,
            })
            .await
        {
            Ok(resp) => {
                let r = resp.into_inner();
                let _ = self.resp_tx.send(Response::TransferResult {
                    accepted: r.accepted,
                    error: r.error,
                });
            }
            Err(e) => {
                let _ = self.resp_tx.send(Response::TransferResult {
                    accepted: false,
                    error: e.to_string(),
                });
            }
        }
    }

    // ── GetRoutingRules ───────────────────────────────────

    pub async fn get_routing_rules(&mut self) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "get_routing_rules".into(),
                    message: "not connected".into(),
                });
                return;
            }
        };

        match client
            .get_routing_rules(GetRoutingRulesRequest { session_id })
            .await
        {
            Ok(resp) => {
                let rules = resp
                    .into_inner()
                    .rules
                    .into_iter()
                    .map(|r| RoutingRuleEntry {
                        steam_id_64: r.steam_id_64,
                        target_server_id: r.target_server_id,
                        priority: r.priority,
                        ttl_seconds: r.ttl_seconds,
                    })
                    .collect();
                let _ = self.resp_tx.send(Response::RoutingRules { rules });
            }
            Err(e) => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "get_routing_rules".into(),
                    message: e.to_string(),
                });
            }
        }
    }

    // ── SetRoutingRules ───────────────────────────────────

    pub async fn set_routing_rules(&mut self, rules: Vec<RoutingRuleEntry>) {
        let (client, session_id) = match (&mut self.client, &self.session_id) {
            (Some(c), Some(s)) => (c, s.clone()),
            _ => {
                let _ = self.resp_tx.send(Response::Error {
                    context: "set_routing_rules".into(),
                    message: "not connected".into(),
                });
                return;
            }
        };

        let proto_rules: Vec<GameRoutingRule> = rules
            .into_iter()
            .map(|r| GameRoutingRule {
                steam_id_64: r.steam_id_64,
                target_server_id: r.target_server_id,
                priority: r.priority,
                ttl_seconds: r.ttl_seconds,
            })
            .collect();

        if let Err(e) = client
            .set_routing_rules(SetRoutingRulesRequest {
                session_id,
                rules: proto_rules,
            })
            .await
        {
            let _ = self.resp_tx.send(Response::Error {
                context: "set_routing_rules".into(),
                message: e.to_string(),
            });
        }
    }

    async fn flush_queue(&mut self) {
        let queue = std::mem::take(&mut self.offline_queue);
        let total = queue.len();
        if total == 0 {
            return;
        }
        output::info(&format!("Flushing {total} queued message(s) after reconnect..."));
        for msg in queue {
            match msg {
                QueuedMessage::SendEvent { hook_name, args_json } => {
                    self.send_event(hook_name, args_json).await;
                }
                QueuedMessage::GetServerList => {
                    self.get_server_list().await;
                }
                QueuedMessage::GetNetworkPlayers => {
                    self.get_network_players().await;
                }
            }
        }
    }

    pub fn has_connect_params(&self) -> bool {
        self.last_connect_params.is_some()
    }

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
                params.server_address,
                params.hostname,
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
