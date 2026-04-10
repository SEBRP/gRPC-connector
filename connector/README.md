# Building

Run the following commands from this directory.

| Target | Command | Output file | Rename to |
| --- | --- | --- | --- |
| win32 | `cargo build --release --target i686-pc-windows-msvc` | `target/i686-pc-windows-msvc/release/gmsv_sebrp_multiserver.dll` | `gmsv_sebrp_multiserver_win32.dll` |
| win64 | `cargo build --release --target x86_64-pc-windows-msvc` | `target/x86_64-pc-windows-msvc/release/gmsv_sebrp_multiserver.dll` | `gmsv_sebrp_multiserver_win64.dll` |
| linux32 | `cargo build --release --target i686-unknown-linux-gnu` | `target/i686-unknown-linux-gnu/release/libgmsv_sebrp_multiserver.so` | `gmsv_sebrp_multiserver_linux.dll` |
| linux64 | `cargo build --release --target x86_64-unknown-linux-gnu` | `target/x86_64-unknown-linux-gnu/release/libgmsv_sebrp_multiserver.so` | `gmsv_sebrp_multiserver_linux64.dll` |

Rename the output file and place it in `garrysmod/lua/bin/`:

> Linux `.so` files are renamed to `.dll` — this is expected by Garry's Mod.
