@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0_scan_ui.ps1" %*
