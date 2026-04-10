use std::pin::Pin;

use tokio::sync::mpsc;
use tokio_stream::{Stream, StreamExt, wrappers::ReceiverStream};
use tonic::{Request, Response, Status};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth;
use crate::player_registry::PlayerRegistry;
use crate::proxy_proto::{
    self,
    proxy_service_server::ProxyService,
    BackendServer, FullConfigUpdate, ProxyConfig, ProxyEvent, ProxySubscribeRequest,
    RegisterProxyRequest, RegisterProxyResponse, ReportClientConnectRequest,
    ReportClientDisconnectRequest, RoutingRule, RoutingRulesUpdate,
};
use crate::proxy_registry::ProxyRegistry;
use crate::registry::{ConnectedServer, Registry};
use crate::routing_store::{RoutingStore, StoredRule};

/// Capacity of the per-proxy event channel.
const PROXY_EVENT_CHANNEL_SIZE: usize = 128;

pub struct ProxyServiceImpl {
    pub proxy_registry: ProxyRegistry,
    pub game_registry: Registry,
    pub routing_store: RoutingStore,
    pub player_registry: PlayerRegistry,
}

#[tonic::async_trait]
impl ProxyService for ProxyServiceImpl {
    async fn register_proxy(
        &self,
        request: Request<RegisterProxyRequest>,
    ) -> Result<Response<RegisterProxyResponse>, Status> {
        let cert_cn = auth::extract_cert_cn(&request)?;
        let req = request.into_inner();

        if cert_cn != req.proxy_id {
            return Err(Status::permission_denied(format!(
                "certificate CN '{}' does not match claimed proxy_id '{}'",
                cert_cn, req.proxy_id,
            )));
        }

        let session_id = Uuid::new_v4().to_string();

        self.proxy_registry
            .register(session_id.clone(), req.proxy_id, req.proxy_address);

        // Build config after registration so the new proxy is included.
        let config = build_proxy_config_for_session(
            &self.proxy_registry,
            &self.game_registry,
            &self.routing_store,
            &session_id,
        );

        // Notify existing proxies and game servers about the new proxy list.
        broadcast_proxy_list(&self.proxy_registry, &self.game_registry);

        Ok(Response::new(RegisterProxyResponse {
            session_id,
            config: Some(config),
        }))
    }

    type SubscribeStream =
        Pin<Box<dyn Stream<Item = Result<ProxyEvent, Status>> + Send + 'static>>;

    async fn subscribe(
        &self,
        request: Request<ProxySubscribeRequest>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        let req = request.into_inner();
        if !self.proxy_registry.is_registered(&req.session_id) {
            return Err(Status::unauthenticated("unknown proxy session"));
        }

        let (event_tx, event_rx) = mpsc::channel::<ProxyEvent>(PROXY_EVENT_CHANNEL_SIZE);
        self.proxy_registry.set_sender(&req.session_id, event_tx);

        // Push initial full config as the first event (excluding self from proxy list).
        let config = build_proxy_config_for_session(
            &self.proxy_registry,
            &self.game_registry,
            &self.routing_store,
            &req.session_id,
        );
        let init_event = ProxyEvent {
            event: Some(proxy_proto::proxy_event::Event::FullConfig(
                FullConfigUpdate { config: Some(config) },
            )),
        };
        self.proxy_registry.send_to_proxy(&req.session_id, init_event);

        metrics::gauge!("proxy_subscribe_streams_active").increment(1.0);

        let session_id = req.session_id.clone();
        let proxy_registry = self.proxy_registry.clone();
        let game_registry = self.game_registry.clone();
        let stream = ReceiverStream::new(event_rx).map(Ok);
        let stream = DropNotifyStream {
            inner: Box::pin(stream),
            session_id,
            proxy_registry,
            game_registry,
        };

        Ok(Response::new(Box::pin(stream)))
    }

    async fn report_client_connect(
        &self,
        request: Request<ReportClientConnectRequest>,
    ) -> Result<Response<()>, Status> {
        let req = request.into_inner();
        if !self.proxy_registry.is_registered(&req.session_id) {
            return Err(Status::unauthenticated("unknown proxy session"));
        }

        info!(
            "Client connect report: steam={} ip={}:{} → server={}",
            req.steam_id_64, req.client_ip, req.client_port, req.backend_server_id,
        );

        self.proxy_registry.report_client_connect(&req.session_id, req.steam_id_64.clone());

        let proxy_id = self.proxy_registry
            .proxy_id_for_session(&req.session_id)
            .unwrap_or_default();
        self.player_registry.update_from_proxy_connect(
            &req.steam_id_64,
            &proxy_id,
            &req.client_ip,
            req.client_port,
            &req.backend_server_id,
        );

        // Push __MultiServer_ClientRealIP to the game server's Subscribe stream.
        let args_json = format!(
            "[\"{}\", \"{}:{}\"]",
            req.steam_id_64, req.client_ip, req.client_port,
        );
        self.game_registry.broadcast_event(
            "",
            "__MultiServer_ClientRealIP".into(),
            args_json,
        );
        metrics::counter!("real_ip_reports_total").increment(1);

        Ok(Response::new(()))
    }

    async fn report_client_disconnect(
        &self,
        request: Request<ReportClientDisconnectRequest>,
    ) -> Result<Response<()>, Status> {
        let req = request.into_inner();
        if !self.proxy_registry.is_registered(&req.session_id) {
            return Err(Status::unauthenticated("unknown proxy session"));
        }

        info!("Client disconnect report: steam={}", req.steam_id_64);

        self.proxy_registry.report_client_disconnect(&req.session_id, &req.steam_id_64);
        self.player_registry.update_from_proxy_disconnect(&req.steam_id_64);

        Ok(Response::new(()))
    }
}

// --- Drop-notifying stream wrapper --------------------------------------------

struct DropNotifyStream {
    inner: Pin<Box<dyn Stream<Item = Result<ProxyEvent, Status>> + Send + 'static>>,
    session_id: String,
    proxy_registry: ProxyRegistry,
    game_registry: Registry,
}

impl Stream for DropNotifyStream {
    type Item = Result<ProxyEvent, Status>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

impl Drop for DropNotifyStream {
    fn drop(&mut self) {
        warn!("Proxy subscribe stream dropped (session {})", self.session_id);
        self.proxy_registry.unregister(&self.session_id);
        metrics::gauge!("proxy_subscribe_streams_active").decrement(1.0);
        // Notify remaining proxies and game servers about the updated proxy list.
        broadcast_proxy_list(&self.proxy_registry, &self.game_registry);
    }
}

// --- Proxy config / broadcast helpers -----------------------------------------

/// Convert connected servers to proxy BackendServer protos.
pub fn servers_to_backend(servers: &[ConnectedServer]) -> Vec<BackendServer> {
    servers
        .iter()
        .map(|s| BackendServer {
            server_id: s.server_id.clone(),
            address: s.server_address.clone(),
            max_players: s.max_players,
            player_count: s.player_count,
            bot_count: s.bot_count,
            password: s.password.clone(),
        })
        .collect()
}

/// Build a `ProxyConfig` snapshot from current state (includes all proxies).
pub fn build_proxy_config(
    proxy_registry: &ProxyRegistry,
    game_registry: &Registry,
    routing_store: &RoutingStore,
) -> ProxyConfig {
    let servers = if proxy_registry.is_startup_ready() {
        servers_to_backend(&game_registry.list_servers_full())
    } else {
        Vec::new()
    };
    ProxyConfig {
        servers,
        routing_rules: stored_rules_to_proto(&routing_store.snapshot()),
        default_server_id: proxy_registry.default_server(),
        offline_message: proxy_registry.offline_message().to_string(),
        proxies: proxy_registry.list_proxy_infos(),
    }
}

/// Build a `ProxyConfig` for a specific session (excludes that proxy from the proxy list).
pub fn build_proxy_config_for_session(
    proxy_registry: &ProxyRegistry,
    game_registry: &Registry,
    routing_store: &RoutingStore,
    session_id: &str,
) -> ProxyConfig {
    let servers = if proxy_registry.is_startup_ready() {
        servers_to_backend(&game_registry.list_servers_full())
    } else {
        Vec::new()
    };
    ProxyConfig {
        servers,
        routing_rules: stored_rules_to_proto(&routing_store.snapshot()),
        default_server_id: proxy_registry.default_server(),
        offline_message: proxy_registry.offline_message().to_string(),
        proxies: proxy_registry.list_proxy_infos_excluding(session_id),
    }
}

/// Broadcast a `FullConfigUpdate` to all connected proxies.
pub fn broadcast_full_config(
    proxy_registry: &ProxyRegistry,
    game_registry: &Registry,
    routing_store: &RoutingStore,
) {
    let config = build_proxy_config(proxy_registry, game_registry, routing_store);
    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::FullConfig(
            FullConfigUpdate { config: Some(config) },
        )),
    });
}

/// Broadcast a `RoutingRulesUpdate` to all connected proxies.
pub fn broadcast_routing_rules(proxy_registry: &ProxyRegistry, rules: &[StoredRule]) {
    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::RoutingRules(
            RoutingRulesUpdate {
                rules: stored_rules_to_proto(rules),
            },
        )),
    });
}

/// Broadcast a player-count/status change for a single server.
pub fn broadcast_server_status(proxy_registry: &ProxyRegistry, server: &ConnectedServer) {
    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::ServerStatus(
            proxy_proto::ServerStatusUpdate {
                server_id: server.server_id.clone(),
                player_count: server.player_count,
                bot_count: server.bot_count,
                max_players: server.max_players,
            },
        )),
    });
}

/// Broadcast a config change (e.g. password) for a single server.
pub fn broadcast_server_config(proxy_registry: &ProxyRegistry, server: &ConnectedServer) {
    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::ServerConfig(
            proxy_proto::ServerConfigUpdate {
                server: Some(BackendServer {
                    server_id: server.server_id.clone(),
                    address: server.server_address.clone(),
                    max_players: server.max_players,
                    player_count: server.player_count,
                    bot_count: server.bot_count,
                    password: server.password.clone(),
                }),
            },
        )),
    });
}

/// Push a TransferCommand to the proxy currently holding a given player.
/// Returns `true` if the player was found and the command was sent.
pub fn send_transfer_command(
    proxy_registry: &ProxyRegistry,
    steam_id_64: &str,
    target_server_id: &str,
) -> bool {
    let Some(session_id) = proxy_registry.find_proxy_for_player(steam_id_64) else {
        return false;
    };
    proxy_registry.send_to_proxy(
        &session_id,
        ProxyEvent {
            event: Some(proxy_proto::proxy_event::Event::TransferCmd(
                proxy_proto::TransferCommand {
                    steam_id_64: steam_id_64.to_string(),
                    target_server_id: target_server_id.to_string(),
                },
            )),
        },
    );
    true
}

/// Broadcast that a server has gone offline.
pub fn broadcast_server_removed(proxy_registry: &ProxyRegistry, server_id: &str) {
    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::ServerRemoved(
            proxy_proto::ServerRemovedUpdate {
                server_id: server_id.to_string(),
            },
        )),
    });
}

/// Broadcast the current proxy list to all proxies and game servers.
/// Each proxy receives the full list and filters out itself by proxy_id.
pub fn broadcast_proxy_list(proxy_registry: &ProxyRegistry, game_registry: &Registry) {
    let all_infos = proxy_registry.list_proxy_infos();

    proxy_registry.broadcast(ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::ProxyList(
            proxy_proto::ProxyListUpdate {
                proxies: all_infos.clone(),
            },
        )),
    });

    // Push to game servers via internal hook.
    #[derive(serde::Serialize)]
    struct Entry {
        proxy_id: String,
        address: String,
    }
    let entries: Vec<Entry> = all_infos
        .iter()
        .map(|p| Entry {
            proxy_id: p.proxy_id.clone(),
            address: p.address.clone(),
        })
        .collect();
    let args_json = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into());
    game_registry.broadcast_event("", "__MultiServer_ProxyList".into(), args_json);
}

fn stored_rules_to_proto(rules: &[StoredRule]) -> Vec<RoutingRule> {
    rules
        .iter()
        .map(|r| RoutingRule {
            steam_id_64: r.steam_id_64.clone(),
            target_server_id: r.target_server_id.clone(),
            priority: r.priority,
            ttl_seconds: r.ttl_seconds,
        })
        .collect()
}
