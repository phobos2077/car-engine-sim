@echo off
rem Builds what has changed, then starts the simulator and opens it in the browser. Close this window to stop it.
rem Words behind it go to the program, e.g.: run.cmd help
setlocal
cd /d "%~dp0"
call "%~dp0build.cmd" || exit /b 1
target\release\engine_sim.exe %* || (pause & exit /b 1)
