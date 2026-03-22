fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);

    // connector/proto — contains multiserver.proto
    let multiserver_proto_dir = manifest_dir.parent().unwrap().join("proto");

    // server-proxy/proto — contains proxy.proto (sibling repo under workspace root)
    let proxy_proto_dir = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("server-proxy")
        .join("proto");

    let file_descriptors = protox::compile(
        &["multiserver.proto", "proxy.proto"],
        &[
            multiserver_proto_dir.to_str().unwrap(),
            proxy_proto_dir.to_str().unwrap(),
        ],
    )?;

    // Daemon is the gRPC server for both services — no client stubs needed.
    tonic_prost_build::configure()
        .build_server(true)
        .build_client(false)
        .compile_fds(file_descriptors)?;

    Ok(())
}
