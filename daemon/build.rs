fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let proto_dir = manifest_dir.parent().unwrap().join("proto");

    // protox::compile(files, includes)
    let file_descriptors = protox::compile(
        &["multiserver.proto"],
        &[proto_dir.to_str().unwrap()],
    )?;

    tonic_prost_build::configure()
        .build_server(true)
        .build_client(false)
        .compile_fds(file_descriptors)?;

    Ok(())
}
