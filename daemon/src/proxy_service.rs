use std::pin::Pin;

use tokio::sync::mpsc;
use tokio_stream::{Stream, StreamExt, wrappers::ReceiverStream};
use tonic::{Request, Response, Status};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth;
use crate::proxy_proto::{
    self,
    proxy_service_server::ProxyService,
    BackendServer, FullConfigUpdate, ProxyConfig, ProxyEvent, ProxySubscribeRequest,
    RegisterProxyRequest, RegisterProxyResponse, ReportClientConnectRequest,
    ReportClientDisconnectRequest, RoutingRule, RoutingRulesUpdate,
};
use crate::proxy_registry::{ClientInfo, ProxyRegistry};
use crate::registry::Registry;
use crate::routing_store::{RoutingStore, StoredRule};

/// Capacity of the per-proxy event channel.
const PROXY_EVENT_CHANNEL_SIZE: usize = 128;

pub struct ProxyServiceImpl {
    pub proxy_registry: ProxyRegistry,
    pub game_registry: Registry,
    pub routing_store: RoutingStore,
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
        let (event_tx, _) = mpsc::channel::<ProxyEvent>(PROXY_EVENT_CHANNEL_SIZE);

        let config = self.build_proxy_config();

        self.proxy_registry
            .register(session_id.clone(), req.proxy_id, event_tx);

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

        // Re-register with fresh sender so the stream actually receives events.
        // (The sender created in register_proxy was a placeholder.)
        if let Some(proxy_id) = self.proxy_registry.proxy_id_for_session(&req.session_id) {
            self.proxy_registry.unregister(&req.session_id);
            self.proxy_registry
                .register(req.session_id.clone(), proxy_id, event_tx);
        }

        // Push initial full config as the first event.
        let config = self.build_proxy_config();
        let init_event = ProxyEvent {
            event: Some(proxy_proto::proxy_event::Event::FullConfig(
                FullConfigUpdate {
                    config: Some(config),
                },
            )),
        };
        self.proxy_registry
            .send_to_proxy(&req.session_id, init_event);

        metrics::gauge!("proxy_subscribe_streams_active")
            .increment(1.0);

        let session_id = req.session_id.clone();
        let proxy_registry = self.proxy_registry.clone();

        let stream = ReceiverStream::new(event_rx).map(Ok);

        // Wrap in a stream that decrements the gauge on drop.
        let stream = DropNotifyStream {
            inner: Box::pin(stream),
            session_id,
            proxy_registry,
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

        let client = ClientInfo {
            steam_id_64: req.steam_id_64.clone(),
            client_ip: req.client_ip.clone(),
            client_port: req.client_port,
            backend_server_id: req.backend_server_id.clone(),
        };
        self.proxy_registry
            .report_client_connect(&req.session_id, client);

        // Push __MultiServer_ClientRealIP to the game server's Subscribe stream.
        // Include client_port so game servers see the full address.
        let args_json = format!(
            "[\"{}\", \"{}:{}\"]",
            req.steam_id_64, req.client_ip, req.client_port,
        );
        self.game_registry.broadcast_event(
            "",  // daemon-originated, no sender to exclude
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

        info!(
            "Client disconnect report: steam={}",
            req.steam_id_64,
        );

        self.proxy_registry
            .report_client_disconnect(&req.session_id, &req.steam_id_64);

        Ok(Response::new(()))
    }
}

impl ProxyServiceImpl {
    /// Build the current ProxyConfig snapshot from game registry state.
    fn build_proxy_config(&self) -> ProxyConfig {
        let servers: Vec<BackendServer> = if self.proxy_registry.is_startup_ready() {
            self.game_registry
                .list_servers()
                .into_iter()
                .map(|s| BackendServer {
                    server_id: s.server_id,
                    address: s.server_address,
                    max_players: s.max_players,
                    player_count: s.player_count,
                    bot_count: s.bot_count,
                    password: s.password,
                })
                .collect()
        } else {
            Vec::new()
        };

        let routing_rules = stored_rules_to_proto(&self.routing_store.snapshot());

        ProxyConfig {
            servers,
            routing_rules,
            default_server_id: self.proxy_registry.default_server(),
            offline_message: self.proxy_registry.offline_message().to_string(),
        }
    }
}

// ─── Drop-notifying stream wrapper ────────────────────────

/// Wraps the event stream so we can clean up when the proxy disconnects.
struct DropNotifyStream {
    inner: Pin<Box<dyn Stream<Item = Result<ProxyEvent, Status>> + Send + 'static>>,
    session_id: String,
    proxy_registry: ProxyRegistry,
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
    }
}

// ─── Routing rules helpers ──────────────────────────────────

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

/// Broadcast a `FullConfigUpdate` to all connected proxies.
pub fn broadcast_full_config(
    proxy_registry: &ProxyRegistry,
    game_registry: &Registry,
    routing_store: &RoutingStore,
) {
    let servers: Vec<BackendServer> = if proxy_registry.is_startup_ready() {
        game_registry
            .list_servers()
            .into_iter()
            .map(|s| BackendServer {
                server_id: s.server_id,
                address: s.server_address,
                max_players: s.max_players,
                player_count: s.player_count,
                bot_count: s.bot_count,
                password: s.password,
            })
            .collect()
    } else {
        Vec::new()
    };

    let routing_rules = stored_rules_to_proto(&routing_store.snapshot());

    let config = ProxyConfig {
        servers,
        routing_rules,
        default_server_id: proxy_registry.default_server(),
        offline_message: proxy_registry.offline_message().to_string(),
    };

    let event = ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::FullConfig(
            FullConfigUpdate {
                config: Some(config),
            },
        )),
    };
    proxy_registry.broadcast(event);
}

/// Broadcast a `RoutingRulesUpdate` to all connected proxies.
pub fn broadcast_routing_rules(proxy_registry: &ProxyRegistry, rules: &[StoredRule]) {
    let event = ProxyEvent {
        event: Some(proxy_proto::proxy_event::Event::RoutingRules(
            RoutingRulesUpdate {
                rules: stored_rules_to_proto(rules),
            },
        )),
    };
    proxy_registry.broadcast(event);
}
