# NHAI Hackathon 8.0 — 3-Minute Live Demo Script

## 1. Zero-API, Windows-7-Ready Pitch (30 sec)
- Show `dist\nhai-dpr-reviewer-win7-x64\nhai-dpr-reviewer.exe` (`12.16 MB`) + `pdfium.dll` (`7.49 MB`).
- Highlight that it runs **100% offline** with **zero external APIs** and is compiled with `thunk-rs` (`6.01` PE subsystem) importing only `kernel32.dll`, `ntdll.dll`, `WS2_32.dll`, and `msvcrt.dll`—running directly on legacy government Windows 7 SP1 / 4 GB RAM desktops.

## 2. Live 15-File / 650-Page `NH-753B` Audit (60 sec)
Run the fast deterministic + PDFium + Hybrid FTS5 RAG pass (`~17 s` across all 15 files including `355 MB` Plan & Profile and `280 MB` Road Furniture drawings):
```powershell
cd C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64
.\nhai-dpr-reviewer.exe audit --input "C:\Users\LENOVO\Desktop\hackathon_8.0\sample_data\extracted" --out "C:\Users\LENOVO\Desktop\hackathon_8.0\sample_outputs" --models ".\models" --title "NH-753B Netrang-Sagbara 4-Laning DPR" --serve 127.0.0.1:8080
```
*(Optional `--enable-llm --llm-max-findings 3` demonstrates in-process `Qwen2.5-1.5B-Instruct` Q4_K_M + Programmatic Citation Verifier Gate.)*

## 3. Interactive Officer HITL Workbench Walkthrough (90 sec)
Open `http://127.0.0.1:8080` in the browser and walk judges through:
1. **Severity Cards & Linear Chainage Strip Map:** Click a red `Critical` pin to jump directly to the finding.
2. **Real `NH-753B` Discrepancies Caught:**
   - **Critical (`IRC-GEO-005`):** 4 horizontal curves with `R = 230.0 m < 250 m` absolute minimum (`Curve Reports NH-753B.xlsx`, `HCR`).
   - **Major (`CMP-CHN-01`):** Mixed `Existing Ch 150+250` inside `Schedule B` Design Chainage Minor Bridge table (`p.40`).
   - **Minor (`SCH-X-08`):** `Schedule D` Annexure-II declared Total Length `24,760.0 m` vs. computed sum `24,756.0 m` (`p.11`).
   - **Major (`CMP-BOQ-01`):** Grouped `#REF!`, `#N/A`, `#VALUE!`, `#DIV/0!` spreadsheet formula errors and duplicate BOQ items.
3. **Human-in-the-Loop Audit Guard:** Click **Confirm** or **Dismiss** (demonstrating the mandatory `>= 10`-char officer rationale and append-only SQLite `audit_log`), and show exported `review_observations.xlsx` + `crops/*.png`.
