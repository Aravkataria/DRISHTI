# DRISHTI — NHAI Hackathon 8.0 Demo Script

## 1. Zero-API, Windows-7-Ready Overview (30 sec)
- Portable Windows 7 SP1 / 10 / 11 runtime (`nhai-dpr-reviewer.exe` `42.94 MB` + `pdfium.dll` + pure-Rust `tract-onnx` & `candle`).
- Compiled with `VC-LTL5` + `YY-Thunks` (`6.01` PE subsystem), importing only `kernel32.dll`, `ntdll.dll`, `WS2_32.dll`, and `msvcrt.dll` — **zero external APIs**.

## 2. Live 15-File / 650-Page `NH-753B` Audit (60 sec)
- **1-Click Browser Mode:** Double-click `launch_silent.vbs` (or `Run_NHAI_DPR_Reviewer.bat`) to open `http://127.0.0.1:8080` immediately with the live 6-step progress bar.
- **CLI Mode:** Run `.\scan` in PowerShell (`demo1.mp4`) for staged `[1/4]` → `[4/4]` terminal output.

## 3. Interactive Officer HITL Workbench Walkthrough (90 sec)
At `100%`, `http://127.0.0.1:8080` auto-loads the **DRISHTI Scrutiny & Validation Workbench**:
1. **Severity Cards & Linear Chainage Strip Map:** 65 findings (`4 Critical`, `60 Major`, `1 Minor`, `0 Advisory`).
2. **Real `NH-753B` Discrepancies Caught:**
   - **Critical (`IRC-GEO-005`):** 4 horizontal curves with `R = 230.0 m < 250 m` absolute minimum (`Curve Reports NH-753B.xlsx`, `p.1`), `[AI-Verified via Qwen2.5-1.5B]`.
   - **Major (`CMP-CHN-01`):** Mixed `Existing Ch 150+250` inside `Schedule B` Design Chainage Minor Bridge table (`p.40`).
   - **Minor (`SCH-X-08`):** `Schedule D` Annexure-II declared Total Length `24,760.0 m` vs. computed sum `24,756.0 m` (`p.11`).
   - **Major (`CMP-BOQ-01`):** `1,373` Excel formula errors and duplicate BOQ items across `201` BOQ entries.
3. **Human-in-the-Loop Audit Guard:** Click **Confirm / Edit Sev / Dismiss** (enforces `>= 10`-char officer rationale logged to SQLite `audit_log`), and inspect `sample_outputs/` (`review_observations.xlsx`, `review_observations.csv`, `review_report.json`, `crops/*.png`).
