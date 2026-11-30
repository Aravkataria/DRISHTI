@echo off
setlocal
set "APP_DIR=%~dp0dist\nhai-dpr-reviewer-win7-x64"
set "DPR_DIR=%~dp0sample_data"
if not "%~1"=="" set "DPR_DIR=%~1"

if exist "%APP_DIR%\launch_silent.vbs" if exist "%APP_DIR%\nhai-dpr-reviewer.exe" (
    wscript.exe //nologo "%APP_DIR%\launch_silent.vbs" "%DPR_DIR%"
    exit /b 0
)

if exist "%~dp0nhai-dpr-reviewer\target\release\dpr-cli.exe" (
    if not exist "%DPR_DIR%" (
        echo [DRISHTI] No sample_data folder found. Opening sample_outputs\appraisal_report.html ...
        start "" "%~dp0sample_outputs\appraisal_report.html"
        exit /b 0
    )
    "%~dp0nhai-dpr-reviewer\target\release\dpr-cli.exe" audit --input "%DPR_DIR%" --out "%~dp0sample_outputs" --title "NHAI DPR Appraisal" --enable-llm --llm-max-findings 3 --serve 127.0.0.1:8080
    exit /b 0
)

echo ============================================================================
echo   DRISHTI - Prebuilt binary not found in this source-only repository.
echo   1. Build from source: cd nhai-dpr-reviewer ^&^& cargo build --release -p dpr-cli
echo   2. Or download the portable Windows release from GitHub Releases:
echo      https://github.com/Aravkataria/DRISHTI/releases
echo ============================================================================
if exist "%~dp0sample_outputs\appraisal_report.html" (
    echo Opening pre-generated NH-753B sample appraisal report...
    start "" "%~dp0sample_outputs\appraisal_report.html"
)
pause
