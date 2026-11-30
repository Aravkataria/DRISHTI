param(
    [string]$InputDir = "$PSScriptRoot\sample_data",
    [string]$Title = "NH-753B (Netrang - Sagbara - Dediapada) 4-Lane DPR"
)

$ErrorActionPreference = "Continue"
Stop-Process -Name nhai-dpr-reviewer -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300
$AppDir = "$PSScriptRoot\dist\nhai-dpr-reviewer-win7-x64"
$Exe = "$AppDir\nhai-dpr-reviewer.exe"
if (-not (Test-Path $Exe)) {
    $Exe = "$PSScriptRoot\nhai-dpr-reviewer\target\release\dpr-cli.exe"
}
if (-not (Test-Path $Exe)) {
    Write-Host "[Error] Compiled binary not found. Build with: cd nhai-dpr-reviewer; cargo build --release -p dpr-cli" -ForegroundColor Red
    Write-Host "        Or download the portable Windows release from https://github.com/Aravkataria/DRISHTI/releases" -ForegroundColor Yellow
    exit 1
}
if (-not (Test-Path $InputDir)) {
    Write-Host "[Error] Input DPR folder not found: $InputDir" -ForegroundColor Red
    Write-Host "        Pass a DPR directory: .\scan `"C:\path\to\dpr_folder`"" -ForegroundColor Yellow
    exit 1
}
$OutDir = if (Test-Path "$AppDir\data") { "$AppDir\data" } else { "$PSScriptRoot\sample_outputs" }
$ModelsDir = "$AppDir\models"

Write-Host "===========================================================================" -ForegroundColor Cyan
Write-Host "DRISHTI : Offline NHAI DPR Review & Technical Validation Engine" -ForegroundColor White
Write-Host "NHAI Hackathon 8.0 | Zero-API Pure-Rust + Local ONNX & Qwen2.5 GGUF" -ForegroundColor Gray
Write-Host "===========================================================================" -ForegroundColor Cyan
Write-Host "[*] Target DPR  : $InputDir"
Write-Host "[*] Timestamp   : $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
Write-Host ""
Write-Host "[1/4] Ingesting PDF / XLSX / PPTX / KMZ & Building Knowledge Graph..." -ForegroundColor Yellow

$stage2Shown = $false
$stage3Shown = $false
$stage4Shown = $false

& $Exe audit --input $InputDir --out $OutDir --models $ModelsDir --title $Title --enable-llm --llm-max-findings 3 2>&1 | ForEach-Object {
    $line = "$_"
    if ($line -match '^\[Ingest\] Discovered=') {
        Write-Host "      $line" -ForegroundColor Green
        if (-not $stage2Shown) {
            Write-Host "`n[2/4] Running PP-OCRv4 Mobile ONNX Vision Inspection..." -ForegroundColor Yellow
            $stage2Shown = $true
        }
    } elseif ($line -match '^\[Vision\]') {
        Write-Host "      $line" -ForegroundColor Green
        if (-not $stage3Shown) {
            Write-Host "`n[3/4] Evaluating Deterministic IRC / MoRTH / Schedule A-D Rules..." -ForegroundColor Yellow
            $stage3Shown = $true
        }
    } elseif ($line -match '^\[LLM\] Running') {
        if (-not $stage3Shown) {
            Write-Host "`n[3/4] Evaluating Deterministic IRC / MoRTH / Schedule A-D Rules..." -ForegroundColor Yellow
            $stage3Shown = $true
        }
        if (-not $stage4Shown) {
            Write-Host "`n[4/4] Running Qwen2.5-1.5B GGUF + Citation Verifier Gate..." -ForegroundColor Yellow
            $stage4Shown = $true
        }
    } elseif ($line -match '^\[LLM\] Citation Verifier Gate:') {
        Write-Host "      $line" -ForegroundColor Green
    } elseif ($line -match '^\[Audit\]') {
        $auditLine = $line
    } elseif ($line -match '^\[Ingest\] processing (.+)\.\.\.') {
        Write-Host "      -> $($Matches[1])" -ForegroundColor DarkGray
    }
}

$report = Get-Content "$OutDir\review_report.json" -Raw | ConvertFrom-Json
$crit = @($report.observations | Where-Object { $_.severity -eq "Critical" }).Count
$maj  = @($report.observations | Where-Object { $_.severity -eq "Major" }).Count
$min  = @($report.observations | Where-Object { $_.severity -eq "Minor" }).Count
$adv  = @($report.observations | Where-Object { $_.severity -eq "Advisory" }).Count

Write-Host ""
Write-Host "===========================================================================" -ForegroundColor Cyan
Write-Host "FINAL DPR SCREENING REPORT: $Title" -ForegroundColor White
Write-Host "===========================================================================" -ForegroundColor Cyan
Write-Host "  * TOTAL OBSERVATIONS   : $($report.observations.Count)"
Write-Host "  * CRITICAL DEFECTS     : $crit" -ForegroundColor Red
Write-Host "  * MAJOR OBSERVATIONS   : $maj" -ForegroundColor Yellow
Write-Host "  * MINOR / ADVISORY     : $min / $adv"
Write-Host "  * OUTPUT ARTIFACTS     : $OutDir"
Write-Host "    - review_report.json | review_observations.csv | appraisal_report.md | appraisal_report.html"
Write-Host "===========================================================================" -ForegroundColor Cyan
