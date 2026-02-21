# Building

Run the following commands from this directory.

| Target   | Command                                                    | Output file                                                                          |
|----------|------------------------------------------------------------|--------------------------------------------------------------------------------------|
| win32    | `cargo build --release --target i686-pc-windows-msvc`               | `target/i686-pc-windows-msvc/debug/gmsv_sebrp_multiserver.dll`                      |
| win64    | `cargo build --release --target x86_64-pc-windows-msvc`             | `target/x86_64-pc-windows-msvc/debug/gmsv_sebrp_multiserver.dll`                    |
| linux    | `cargo build --release --target i686-unknown-linux-gnu`             | `target/i686-unknown-linux-gnu/debug/libgmsv_sebrp_multiserver.so`                  |
| linux64  | `cargo build --release --target x86_64-unknown-linux-gnu`           | `target/x86_64-unknown-linux-gnu/debug/libgmsv_sebrp_multiserver.so`                |

## Renaming & placement

Rename the output file and place it in `garrysmod/lua/bin/`:

| Platform | Rename to                              |
|----------|----------------------------------------|
| win32    | `gmsv_sebrp_multiserver_win32.dll`     |
| win64    | `gmsv_sebrp_multiserver_win64.dll`     |
| linux    | `gmsv_sebrp_multiserver_linux.dll`     |
| linux64  | `gmsv_sebrp_multiserver_linux64.dll`   |

> Linux `.so` files are renamed to `.dll` — this is expected by Garry's Mod.
