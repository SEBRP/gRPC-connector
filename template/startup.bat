@echo off

:: Kill any running instance first
::taskkill /f /im srcds.exe 2>nul

:: ================================================================
::  Edit the line below to configure your server
:: ================================================================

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
