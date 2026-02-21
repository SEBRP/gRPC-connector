#![allow(unsafe_op_in_unsafe_fn)]
#[macro_use]
extern crate gmod;

mod client;
mod lua_api;
mod runtime;

/// Generated protobuf / tonic code.
pub mod proto {
    tonic::include_proto!("multiserver");
}

#[gmod13_open]
unsafe fn gmod13_open(lua: gmod::lua::State) -> i32 {
    println!("[MultiServer] Connector loaded — seb-roleplay.de");

    // Start the background gRPC thread
    runtime::start();

    // Register Lua API + Think hook
    lua_api::register(lua);

    0
}

#[gmod13_close]
unsafe fn gmod13_close(lua: gmod::lua::State) -> i32 {
    println!("[MultiServer] Shutting down connector...");

    // Send disconnect before unloading
    runtime::send_command(runtime::Command::Disconnect);

    // Unregister Lua hooks
    lua_api::unregister(lua);

    0
}