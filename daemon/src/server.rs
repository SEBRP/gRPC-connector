use std::pin::Pin;

use tokio_stream::{wrappers::BroadcastStream, iter as stream_iter, Stream, StreamExt};
use tonic::{Request, Response, Status};
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::auth;
use crate::config::Config;
use crate::registry::Registry;

use crate::proto::{
    multi_server_service_server::MultiServerService,
    HeartbeatRequest, HeartbeatResponse,
    RegisterRequest, RegisterResponse,
    SendEventRequest, ServerEvent,
    ServerListRequest, ServerListResponse,
    SubscribeRequest, UnregisterRequest,
};

pub struct MultiServerImpl {
    pub config: Config,
    pub registry: Registry,
}

#[tonic::async_trait]
impl MultiServerService for MultiServerImpl {
    // ── Register ──────────────────────────────────────────

    async fn register(
        &self,
        request: Request<RegisterRequest>,
    ) -> Result<Response<RegisterResponse>, Status> {
        let peer = request.remote_addr().map(|a| a.to_string()).unwrap_or_else(|| "unknown".into());
        // Verify the client certificate CN before consuming the request
        let cert_cn = auth::extract_cert_cn(&request)?;
        let req = request.into_inner();
        let info = req
            .server_info
            .ok_or_else(|| Status::invalid_argument("server_info is required"))?;

        info!(
            peer = %peer,
            server_id = %info.server_id,
            display_name = %info.display_name,
            map = %info.map,
            gamemode = %info.gamemode,
            max_players = info.max_players,
            "register request received"
        );

        // The certificate CN must match the claimed server_id
        if cert_cn != info.server_id {
            return Err(Status::permission_denied(format!(
                "certificate CN '{}' does not match claimed server_id '{}'",
                cert_cn, info.server_id
            )));
        }

        let session_id = Uuid::new_v4().to_string();
        self.registry
            .register(session_id.clone(), info.server_id.clone(), &info);

        info!(
            server_id = %info.server_id,
            session_id = %session_id,
            peer = %peer,
            "server registered successfully"
        );

        // Notify all connected servers about the updated server list
        self.registry.broadcast_server_list_update(&info.server_id);

        Ok(Response::new(RegisterResponse {
            session_id,
            success: true,
            error_message: String::new(),
        }))
    }

    // ── Unregister ────────────────────────────────────────

    async fn unregister(
        &self,
        request: Request<UnregisterRequest>,
    ) -> Result<Response<()>, Status> {
        let session_id = request.into_inner().session_id;
        info!(session_id = %session_id, "unregister request received");
        if self.registry.unregister(&session_id) {
            info!(session_id = %session_id, "server unregistered successfully");
        } else {
            warn!(session_id = %session_id, "unregister for unknown session — ignoring");
        }
        Ok(Response::new(()))
    }

    // ── Heartbeat ─────────────────────────────────────────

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
            session_id = %req.session_id,
            map = %info.map,
            player_count = info.player_count,
            max_players = info.max_players,
            "heartbeat received"
        );

        let ack = self.registry.heartbeat(&req.session_id, &info);
        if !ack {
            warn!(session_id = %req.session_id, "heartbeat for unknown session");
        }
        Ok(Response::new(HeartbeatResponse {
            acknowledged: ack,
        }))
    }

    // ── SendEvent ─────────────────────────────────────────

    async fn send_event(
        &self,
        request: Request<SendEventRequest>,
    ) -> Result<Response<()>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        info!(
            session_id = %req.session_id,
            hook_name = %req.hook_name,
            args = %req.args_json,
            "send_event received"
        );

        let receivers = self.registry.broadcast_event(
            &req.session_id,
            req.hook_name.clone(),
            req.args_json,
        );
        info!(
            hook_name = %req.hook_name,
            receivers,
            "event broadcast to {} receiver(s)", receivers
        );
        Ok(Response::new(()))
    }

    // ── Subscribe (server-streaming) ──────────────────────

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

        info!(
            session_id = %req.session_id,
            "new subscriber opened stream"
        );

        let rx = self.registry.subscribe();
        let session_id = req.session_id.clone();

        // Resolve the subscriber's own server_id so we can filter out their own events.
        let own_server_id = self
            .registry
            .server_id_for_session(&session_id)
            .unwrap_or_default();

        let stream = BroadcastStream::new(rx).filter_map(move |result| {
            match result {
                Ok(event) => {
                    // Never send a server its own events back.
                    if event.source_server_id == own_server_id {
                        return None;
                    }
                    debug!(
                        subscriber = %session_id,
                        source = %event.source_server_id,
                        hook = %event.hook_name,
                        "dispatching event to subscriber"
                    );
                    Some(Ok(event))
                }
                Err(e) => {
                    warn!("subscriber lagged: {e}");
                    None
                }
            }
        });

        // Build the initial server-list snapshot and send it as the very first
        // item on the stream so the new subscriber is immediately up to date.
        let initial_event = {
            let servers = self.registry.list_servers();
            let args_json = serde_json::to_string(&servers
                .iter()
                .map(|s| serde_json::json!({
                    "server_id":    s.server_id,
                    "display_name": s.display_name,
                    "map":          s.map,
                    "gamemode":     s.gamemode,
                    "player_count": s.player_count,
                    "max_players":  s.max_players,
                }))
                .collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into());
            ServerEvent {
                source_server_id: "daemon".into(),
                hook_name: "__MultiServer_ServerListUpdate".into(),
                args_json,
            }
        };
        let combined = stream_iter(vec![Ok(initial_event)]).chain(stream);

        Ok(Response::new(Box::pin(combined)))
    }

    // ── GetServerList ─────────────────────────────────────

    async fn get_server_list(
        &self,
        request: Request<ServerListRequest>,
    ) -> Result<Response<ServerListResponse>, Status> {
        let req = request.into_inner();
        auth::require_session(
            &req.session_id,
            &self.registry,
        )?;

        let servers = self.registry.list_servers();
        info!(
            session_id = %req.session_id,
            count = servers.len(),
            "server list requested"
        );
        for s in &servers {
            debug!(
                server_id = %s.server_id,
                display_name = %s.display_name,
                map = %s.map,
                players = "{}/{}", s.player_count, s.max_players,
                "  └─ server entry"
            );
        }
        Ok(Response::new(ServerListResponse { servers }))
    }
}
