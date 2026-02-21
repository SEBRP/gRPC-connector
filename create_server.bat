@echo off
setlocal EnableDelayedExpansion

:: ============================================================
::  GMod Dedicated Server Creator / Updater
::  Uses SteamCMD to install or update, then syncs template files
:: ============================================================

set "STEAMCMD=F:\SteamLibrary\steamcmd\steamcmd.exe"
set "SERVERS_DIR=F:\gmod\multi-server\servers"
set "TEMPLATE_DIR=F:\gmod\multi-server\template"
set "GMOD_APP_ID=4020"

:: ── Verify SteamCMD exists ───────────────────────────────────
if not exist "%STEAMCMD%" (
    echo [ERROR] SteamCMD not found at: %STEAMCMD%
    echo         Please update the STEAMCMD variable in this script.
    pause
    exit /b 1
)

:: ── Verify template folder exists ───────────────────────────
if not exist "%TEMPLATE_DIR%" (
    echo [WARN]  Template folder not found at: %TEMPLATE_DIR%
    echo         No template files will be copied.
    set "HAS_TEMPLATE=0"
) else (
    set "HAS_TEMPLATE=1"
)

echo.
echo  =====================================================
echo   GMod Dedicated Server - Creator
echo  =====================================================
echo   SteamCMD  : %STEAMCMD%
echo   Servers   : %SERVERS_DIR%
echo   Template  : %TEMPLATE_DIR%
echo  =====================================================
echo.

:: ── Ask for server name ──────────────────────────────────────
:ask_name
set /p "SERVER_NAME=Enter new server name (no spaces, e.g. sandbox_01): "

if "%SERVER_NAME%"=="" (
    echo [ERROR] Server name cannot be empty.
    goto ask_name
)

:: Replace spaces just in case
set "SERVER_NAME=%SERVER_NAME: =_%"

set "SERVER_DIR=%SERVERS_DIR%\%SERVER_NAME%"

set "IS_UPDATE=0"
if exist "%SERVER_DIR%" (
    echo.
    echo [INFO]  Server "%SERVER_NAME%" already exists. Running in UPDATE mode.
    echo         Existing configs and addons will NOT be deleted.
    set "IS_UPDATE=1"
)

:: ── Summary before proceeding ───────────────────────────────
echo.
echo  +-----------------------------------------------------+
echo  ^|  Server Name : %SERVER_NAME%
echo  ^|  Install Dir : %SERVER_DIR%
echo  ^|  App ID      : %GMOD_APP_ID% (Garry's Mod DS)
echo  ^|  Template    : %TEMPLATE_DIR%
if "%IS_UPDATE%"=="1" (
echo  ^|  Mode        : UPDATE ^(existing files kept^)
) else (
echo  ^|  Mode        : FRESH INSTALL
)
echo  +-----------------------------------------------------+
echo.
set /p "CONFIRM=Proceed? (y/n): "
if /i not "%CONFIRM%"=="y" (
    echo Aborted.
    pause
    exit /b 0
)

:: ── Step 1: Create server directory ─────────────────────────
echo.
echo [1/3] Creating server directory...
if not exist "%SERVER_DIR%" mkdir "%SERVER_DIR%"
echo       %SERVER_DIR%

:: ── Step 2: Download / update via SteamCMD ──────────────────
echo.
if "%IS_UPDATE%"=="1" (
    echo [2/3] Updating GMod Dedicated Server via SteamCMD...
) else (
    echo [2/3] Downloading GMod Dedicated Server via SteamCMD...
)
echo       This may take a while depending on your connection.
echo.

"%STEAMCMD%" ^
    +login anonymous ^
    +force_install_dir "%SERVER_DIR%" ^
    +app_update %GMOD_APP_ID% validate ^
    +quit

if %ERRORLEVEL% neq 0 (
    echo.
    echo [ERROR] SteamCMD exited with code %ERRORLEVEL%.
    echo         The server files may be incomplete.
    pause
    exit /b %ERRORLEVEL%
)

echo.
echo       SteamCMD finished successfully.

:: ── Step 3: Copy template files ─────────────────────────────
echo.
echo [3/3] Copying template files...

if "%HAS_TEMPLATE%"=="0" (
    echo       [SKIP] No template folder found, skipping copy.
    goto done
)

:: xcopy /E = subdirs, /I = treat dest as dir, /Y = overwrite without prompt
:: /Q = quiet mode
xcopy "%TEMPLATE_DIR%\*" "%SERVER_DIR%\" /E /I /Y /Q

if %ERRORLEVEL% neq 0 (
    echo [WARN] Some template files may not have copied correctly.
    echo        xcopy exited with code %ERRORLEVEL%.
) else (
    echo       Template files copied successfully.
)

echo.
echo       Applying per-server configuration...
call :apply_config "%SERVER_DIR%" "%SERVER_NAME%"

:done
echo.
echo  =====================================================
echo   Server "%SERVER_NAME%" is ready!
echo   Location: %SERVER_DIR%
echo  =====================================================
echo.
echo  Next steps:
echo   1. Open %SERVER_DIR%\startup.bat
echo   2. Set SV_HOSTNAME to your server name
echo   3. Set SV_GSLT to your GSLT token (required^!^)
echo   4. Adjust gamemode, map, maxplayers as needed
echo   5. Update SERVER_TOKEN in garrysmod\lua\autorun\server\multi_server_sebrp.lua
echo   6. Run startup.bat to launch the server
echo.
pause
exit /b 0

:: ─── Replaces {{PLACEHOLDER}} tokens in the multiserver connector Lua ─────────
:: Usage: call :apply_config "<server_dir>" "<server_name>"
:apply_config
set "_DIR=%~1"
set "_NAME=%~2"
set "_LUA=%_DIR%\garrysmod\lua\autorun\server\multi_server_sebrp.lua"
if not exist "%_LUA%" (
    echo       [SKIP] Multiserver lua not found, skipping config.
    goto :eof
)
powershell -NoProfile -Command "$n='%_NAME%'; $f='%_LUA%'; $c=[IO.File]::ReadAllText($f); $c=$c -replace '\{\{SERVER_ID\}\}',$n -replace '\{\{SERVER_TOKEN\}\}',('change-me-'+$n+'-token') -replace '\{\{DISPLAY_NAME\}\}',([Globalization.CultureInfo]::CurrentCulture.TextInfo.ToTitleCase($n.ToLower() -replace '[_-]',' ')); [IO.File]::WriteAllText($f,$c)"
if %ERRORLEVEL% neq 0 (
    echo       [WARN] Placeholder substitution failed.
) else (
    echo       Server config applied: SERVER_ID=%_NAME%, DISPLAY_NAME auto-set.
)
goto :eof
