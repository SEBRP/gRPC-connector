use std::pin::Pin;

use tokio_stream::{wrappers::BroadcastStream, iter as stream_iter, Stream, StreamExt};
use tonic::{Request, Response, Status};
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::auth;
use crate::proxy_registry::ProxyRegistry;
use crate::proxy_service;
use crate::registry::Registry;
use crate::routing_store::{self, RoutingStore};

use crate::proto::{
    multi_server_service_server::MultiServerService,
    GameRoutingRule, GetRoutingRulesRequest, GetRoutingRulesResponse,
    HeartbeatRequest, HeartbeatResponse,
    NetworkPlayersRequest, NetworkPlayersResponse,
    PlayerTransferRequest, PlayerTransferResponse,
    RegisterRequest, RegisterResponse,
    SendEventRequest, ServerEvent,
    ServerListRequest, ServerListResponse,
    SetRoutingRulesRequest, SubscribeRequest, UnregisterRequest,
};

pub struct MultiServerImpl {
    pub registry: Registry,
    pub routing_store: RoutingStore,
    pub proxy_registry: ProxyRegistry,
}

#[tonic::async_trait]
impl MultiServerService for MultiServerImpl {
    async fn register(
        &self,
        request: Request<RegisterRequest>,
    ) -> Result<Response<RegisterResponse>, Status> {
        let peer = request.remote_addr().map(|a| a.to_string()).unwrap_or_else(|| "unknown".into());
        let cert_cn = auth::extract_cert_cn(&request)?;
        let req = request.into_inner();
        let info = req
            .server_info
            .ok_or_else(|| Status::invalid_argument("server_info is required"))?;

        info!(
            "Register request for {} : {} - ({}) [{}, {}, {}] via {}",
            info.server_id, info.server_address, info.hostname, info.map, info.gamemode, info.max_players, peer
        );

        if cert_cn != info.server_id {
            return Err(Status::permission_denied(format!(
                "certificate CN '{}' does not match claimed server_id '{}'",
                cert_cn, info.server_id
            )));
        }

        let session_id = Uuid::new_v4().to_string();
        self.registry
            .register(session_id.clone(), info.server_id.clone(), &info);

        let label = self.registry.label_for_session(&session_id);
        info!("{label} registered from {peer}");

        self.registry.broadcast_server_list_update(&info.server_id);

        Ok(Response::new(RegisterResponse {
            session_id,
            success: true,
            error_message: String::new(),
        }))
    }

    async fn unregister(
        &self,
        request: Request<UnregisterRequest>,
    ) -> Result<Response<()>, Status> {
        let session_id = request.into_inner().session_id;
        let label = self.registry.label_for_session(&session_id);
        info!("{label} — unregister request received");
        if self.registry.unregister(&session_id) {
            info!("{label} — unregistered successfully");
        } else {
            warn!("{label} — unregister for unknown session, ignoring");
        }
        Ok(Response::new(()))
    }

    async fn heartbeat(
        &self,
        request: Request<HeartbeatRequest>,
    ) -> Result<Response<HeartbeatResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        let info = req
            .server_info
            .ok_or_else(|| Status::invalid_argument("server_info is required"))?;

        debug!(
            "heartbeat from {} ({}) map={} players={}/{}",
            info.hostname, info.server_address, info.map, info.player_count, info.max_players
        );

        let ack = self.registry.heartbeat(
            &req.session_id,
            &info,
            req.player_steam_ids,
            req.players_updated,
        );
        if !ack {
            warn!("heartbeat for unknown session {}", req.session_id);
        }
        Ok(Response::new(HeartbeatResponse {
            acknowledged: ack,
        }))
    }

    async fn send_event(
        &self,
        request: Request<SendEventRequest>,
    ) -> Result<Response<()>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        let label = self.registry.label_for_session(&req.session_id);

        let receivers = self.registry.broadcast_event(
            &req.session_id,
            req.hook_name.clone(),
            req.args_json.clone(),
        );
        info!(
            "{label} broadcast '{}' to {} receiver(s) — args: {}",
            req.hook_name, receivers, req.args_json
        );
        Ok(Response::new(()))
    }

    type SubscribeStream =
        Pin<Box<dyn Stream<Item = Result<ServerEvent, Status>> + Send + 'static>>;

    async fn subscribe(
        &self,
        request: Request<SubscribeRequest>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        let label = self.registry.label_for_session(&req.session_id);
        info!("Started Listening - {label}");
        metrics::counter!("grpc_subscriptions_total").increment(1);

        let rx = self.registry.subscribe();
        let session_id = req.session_id.clone();

        let own_server_id = self
            .registry
            .server_id_for_session(&session_id)
            .unwrap_or_default();

        let stream = BroadcastStream::new(rx).filter_map(move |result| {
            match result {
                Ok(event) => {
                    if event.source_server_id == own_server_id {
                        return None;
                    }
                    debug!(
                        "dispatching '{}' from {} to subscriber {session_id}",
                        event.hook_name, event.source_server_id
                    );
                    Some(Ok(event))
                }
                Err(e) => {
                    warn!("subscriber lagged: {e}");
                    None
                }
            }
        });

        let initial_server_list = {
            let servers = self.registry.list_servers();
            let args_json = serde_json::to_string(&servers
                .iter()
                .map(|s| serde_json::json!({
                    "server_id":      s.server_id,
                    "server_address": s.server_address,
                    "hostname":       s.hostname,
                    "map":            s.map,
                    "gamemode":       s.gamemode,
                    "player_count":   s.player_count,
                    "max_players":    s.max_players,
                }))
                .collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into());
            ServerEvent {
                source_server_id: "daemon".into(),
                hook_name: "__MultiServer_ServerListUpdate".into(),
                args_json,
            }
        };

        let initial_network_players = {
            let entries = self.registry.get_network_players();
            let args_json = serde_json::to_string(
                &entries.iter().map(|e| serde_json::json!({
                    "server_id": e.server_id,
                    "steam_ids": e.steam_ids,
                })).collect::<Vec<_>>()
            ).unwrap_or_else(|_| "[]".into());
            ServerEvent {
                source_server_id: "daemon".into(),
                hook_name: "__MultiServer_NetworkPlayers".into(),
                args_json,
            }
        };

        let combined = stream_iter(vec![
            Ok(initial_server_list),
            Ok(initial_network_players),
        ])
        .chain(stream);

        Ok(Response::new(Box::pin(combined)))
    }

    async fn get_server_list(
        &self,
        request: Request<ServerListRequest>,
    ) -> Result<Response<ServerListResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        let label = self.registry.label_for_session(&req.session_id);
        let servers = self.registry.list_servers();
        info!("{label} requested server list ({} servers)", servers.len());
        for s in &servers {
            debug!(
                "  └─ {} ({}) [id: {}] map={} players={}/{}",
                s.hostname, s.server_address, s.server_id, s.map, s.player_count, s.max_players
            );
        }
        Ok(Response::new(ServerListResponse { servers }))
    }

    async fn get_network_players(
        &self,
        request: Request<NetworkPlayersRequest>,
    ) -> Result<Response<NetworkPlayersResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(&req.session_id, &self.registry)?;

        let label = self.registry.label_for_session(&req.session_id);
        let servers = self.registry.get_network_players();
        let total: usize = servers.iter().map(|e| e.steam_ids.len()).sum();
        info!("{label} requested network players ({total} across {} servers)", servers.len());
        Ok(Response::new(NetworkPlayersResponse { servers }))
    }

    // ── Routing rules ──────────────────────────────────────────

    async fn get_routing_rules(
        &self,
        request: Request<GetRoutingRulesRequest>,
    ) -> Result<Response<GetRoutingRulesResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(&req.session_id, &self.registry)?;

        let rules = self
            .routing_store
            .snapshot()
            .into_iter()
            .map(|r| GameRoutingRule {
                steam_id_64: r.steam_id_64,
                target_server_id: r.target_server_id,
                priority: r.priority,
                ttl_seconds: r.ttl_seconds,
            })
            .collect();

        Ok(Response::new(GetRoutingRulesResponse { rules }))
    }

    async fn set_routing_rules(
        &self,
        request: Request<SetRoutingRulesRequest>,
    ) -> Result<Response<()>, Status> {
        let req = request.into_inner();
        auth::require_session(&req.session_id, &self.registry)?;
        let label = self.registry.label_for_session(&req.session_id);

        let stored_rules: Vec<_> = req
            .rules
            .into_iter()
            .map(|r| routing_store::StoredRule {
                steam_id_64: r.steam_id_64,
                target_server_id: r.target_server_id,
                priority: r.priority,
                expires_at: routing_store::ttl_to_expiry(r.ttl_seconds),
                ttl_seconds: r.ttl_seconds,
                source: routing_store::RuleSource::GameServer,
            })
            .collect();

        let count = self.routing_store.replace_all(stored_rules);
        info!("{label} set {count} routing rule(s)");

        // Broadcast updated rules to all proxies.
        let snapshot = self.routing_store.snapshot();
        proxy_service::broadcast_routing_rules(&self.proxy_registry, &snapshot);

        metrics::counter!("routing_rules_set_total").increment(1);

        Ok(Response::new(()))
    }

    async fn request_player_transfer(
        &self,
        request: Request<PlayerTransferRequest>,
    ) -> Result<Response<PlayerTransferResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(&req.session_id, &self.registry)?;
        let label = self.registry.label_for_session(&req.session_id);
        info!(
            "{label} requested transfer: steam={} → server={}",
            req.player_steam_id_64, req.target_server_id,
        );

        // Find which proxy holds this player and push a TransferCommand.
        let proxy_session = self.proxy_registry.find_proxy_for_player(&req.player_steam_id_64);
        match proxy_session {
            Some(session_id) => {
                let event = crate::proxy_proto::ProxyEvent {
                    event: Some(crate::proxy_proto::proxy_event::Event::TransferCmd(
                        crate::proxy_proto::TransferCommand {
                            steam_id_64: req.player_steam_id_64.clone(),
                            target_server_id: req.target_server_id.clone(),
                        },
                    )),
                };
                self.proxy_registry.send_to_proxy(&session_id, event);
                info!(
                    "{label} transfer accepted: steam={} → {} (via proxy session {})",
                    req.player_steam_id_64, req.target_server_id, session_id,
                );
                metrics::counter!("player_transfers_total", "result" => "accepted").increment(1);
                Ok(Response::new(PlayerTransferResponse {
                    accepted: true,
                    error: String::new(),
                }))
            }
            None => {
                let msg = format!(
                    "player {} not found on any connected proxy",
                    req.player_steam_id_64,
                );
                warn!("{label} transfer rejected: {msg}");
                metrics::counter!("player_transfers_total", "result" => "not_found").increment(1);
                Ok(Response::new(PlayerTransferResponse {
                    accepted: false,
                    error: msg,
                }))
            }
        }
    }
}
