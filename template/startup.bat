@echo off

:: Kill any running instance first
::taskkill /f /im srcds.exe 2>nul

:: ================================================================
::  Edit the line below to configure your server
:: ================================================================

:: ================================================================
::  Environment variables (read by the binary modules at runtime)
::  Uncomment and set these to override the Lua-level defaults.
:: ================================================================
:: set MULTISERVER_DAEMON_ADDR=127.0.0.1:50051
:: set MULTISERVER_SERVER_ID=my_server
:: set VOICE_RELAY_ADDR=127.0.0.1
:: set VOICE_RELAY_PORT=4000

start srcds.exe ^
    -condebug ^
    -console ^
    -game garrysmod ^
    +gamemode sandbox ^
    +map gm_construct ^
    +maxplayers 16 ^
    -tickrate 33 ^
    -port 27015 ^
    +host_workshop_collection YOUR_COLLECTION_ID
    ::+sv_setsteamaccount YOUR_GSLT_TOKEN_HERE
