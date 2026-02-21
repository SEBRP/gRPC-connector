use crate::config::Config;
use tonic::Status;

/// Validate that a `session_id` belongs to a registered session.
/// This is a lightweight check used by most RPCs after registration.
pub fn require_session(session_id: &str, registry: &crate::registry::Registry) -> Result<(), Status> {
    if !registry.is_registered(session_id) {
        return Err(Status::unauthenticated("invalid or expired session_id"));
    }
    Ok(())
}

/// Validate a server_token + server_id pair during registration.
pub fn validate_register_token(config: &Config, server_id: &str, token: &str) -> Result<(), Status> {
    if !config.validate_token(server_id, token) {
        return Err(Status::permission_denied("invalid server token"));
    }
    Ok(())
}
