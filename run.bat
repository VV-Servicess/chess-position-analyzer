@echo off
rem Start Chess Position Analyzer. Builds the release binary on first run.
setlocal
cd /d "%~dp0"
set "APP=%~dp0target\release\chess-position-analyzer.exe"

if not exist "%APP%" (
    where cargo >nul 2>nul
    if errorlevel 1 (
        echo Chess Position Analyzer is not built yet and Cargo was not found.
        echo Install Rust from https://rustup.rs and then run: cargo build --release
        pause
        exit /b 1
    )
    echo Building Chess Position Analyzer for the first time...
    cargo build --release
    if errorlevel 1 (
        echo Build failed.
        pause
        exit /b 1
    )
)

start "" "%APP%" %*
