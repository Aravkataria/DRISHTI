@echo off
setlocal
set "APP_DIR=%~dp0dist\nhai-dpr-reviewer-win7-x64"
set "DPR_DIR=%~dp0sample_data"
if not "%~1"=="" set "DPR_DIR=%~1"
wscript.exe //nologo "%APP_DIR%\launch_silent.vbs" "%DPR_DIR%"
