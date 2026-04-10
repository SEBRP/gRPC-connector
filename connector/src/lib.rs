#![allow(unsafe_op_in_unsafe_fn)]
#[macro_use]
extern crate gmod;

mod client;
mod lua_api;
mod output;
mod real_ip;
mod rejection_messages;
mod runtime;

pub mod proto {
    tonic::include_proto!("multiserver");
}

#[gmod13_open]
unsafe fn gmod13_open(lua: gmod::lua::State) -> i32 {
    
    runtime::start();
    
    lua_api::register(lua);
    
    output::info(concat!("Version ", env!("CARGO_PKG_VERSION"), " loaded!"));
    0
}

#[gmod13_close]
unsafe fn gmod13_close(lua: gmod::lua::State) -> i32 {
    output::info("Shutting down connector...");

    runtime::send_command(runtime::Command::Disconnect);

    lua_api::unregister(lua);

    0
}