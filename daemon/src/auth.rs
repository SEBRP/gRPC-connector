use tonic::Status;
use tonic::transport::server::{TlsConnectInfo, TcpConnectInfo};
use x509_parser::prelude::*;

/// Validate that a session_id belongs to a registered session.
/// Lightweight check used by all RPCs after initial registration.
pub fn require_session(session_id: &str, registry: &crate::registry::Registry) -> Result<(), Status> {
    if !registry.is_registered(session_id) {
        return Err(Status::unauthenticated("invalid or expired session_id"));
    }
    Ok(())
}

/// Extract the Common Name from the mTLS peer certificate attached to a gRPC request.
/// The CN is used as the server's identity — it must match the claimed `server_id` in
/// the `RegisterRequest` body.
pub fn extract_cert_cn<T>(request: &tonic::Request<T>) -> Result<String, Status> {
    let tls_info = request
        .extensions()
        .get::<TlsConnectInfo<TcpConnectInfo>>()
        .ok_or_else(|| Status::unauthenticated("no TLS connection info — is mTLS configured?"))?;

    let certs = tls_info
        .peer_certs()
        .ok_or_else(|| Status::unauthenticated("no client certificate provided"))?;

    let cert_der = certs
        .first()
        .ok_or_else(|| Status::unauthenticated("empty client certificate chain"))?;

    parse_cn(cert_der.as_ref())
        .ok_or_else(|| Status::unauthenticated("could not extract CN from client certificate"))
}

fn parse_cn(cert_der: &[u8]) -> Option<String> {
    let (_, cert) = X509Certificate::from_der(cert_der).ok()?;
    cert.subject()
        .iter_common_name()
        .next()
        .and_then(|cn| cn.as_str().ok())
        .map(|s| s.to_string())
}
