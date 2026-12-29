@echo off
rem Builds the simulator: target\release\engine_sim.exe
rem   build.cmd web   also builds the browser version into the folder "site"
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul || (echo Rust is missing: https://rustup.rs & goto failed)
cargo build --release || (echo. & echo If the file is in use: close the running simulator first. & goto failed)
if /i not "%~1"=="web" exit /b 0
rustup target add wasm32-unknown-unknown || goto failed
cargo rustc --release --lib --crate-type cdylib --target wasm32-unknown-unknown || goto failed
target\release\engine_sim.exe site site target\wasm32-unknown-unknown\release\engine_sim.wasm || goto failed
exit /b 0

:failed
pause
exit /b 1
