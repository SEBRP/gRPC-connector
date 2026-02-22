@echo off
:: Starts every server found in servers\*\startup.bat in its own window.

set "SERVERS_DIR=%~dp0servers"

for /d %%D in ("%SERVERS_DIR%\*") do (
    set "NAME=%%~nxD"
    if exist "%%D\startup.bat" (
        echo [start_servers] Starting '%%~nxD'...
        start "gmod_%%~nxD" /D "%%D" cmd /c startup.bat
    ) else (
        echo [start_servers] Skipping '%%~nxD' -- no startup.bat found
    )
)

echo [start_servers] All servers launched.
