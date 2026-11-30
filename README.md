<p align="center">
  <img src="assets/logo-light.png#gh-light-mode-only" alt="DRISHTI Logo" width="160">
  <img src="assets/logo-dark.png#gh-dark-mode-only" alt="DRISHTI Logo" width="160">
</p>

# DRISHTI — Deterministic-First Offline NHAI DPR Review & Validation Engine

> **Status:** **IMPLEMENTED & VERIFIED** (`14/14` workspace unit tests passed | Windows 7 SP1 / 10 / 11 Portable | 100% Offline Local AI)  
> **Target Event:** **NHAI Innovation Hackathon 8.0** (Submission Deadline: **07 December 2026, 11:00 AM IST**)

---

## 1. Executive Overview & "Deterministic-First" Philosophy
**DRISHTI** automates technical scrutiny and validation of **National Highway Detailed Project Reports (DPRs)** across Main Reports, Design Chapters, Schedules A–D, Engineering Drawings (Plan & Profile, TCS, Road Furniture), BOQs, Cost Estimates, and KMZ alignments.

Per the NHAI Hackathon 8.0 mandate for **reliability, explainability, and Human-in-the-Loop (HITL) governance**, DRISHTI **never lets a probabilistic LLM perform engineering math or invent IRC clauses**:
1. **Canonical Knowledge Graph (`DprKnowledgeGraph`):** Normalizes PDFs (`pdfium.dll` + `lopdf`), Excel workbooks (`calamine`), PPTX briefings, and KMZ files into SQLite + FTS5 using **exact integer-millimeter (`i64`) chainages**.
2. **Pure-Rust Deterministic Validators First:** Executes `IRC:SP:84-2019`, `IRC:37-2018`, MoRTH Circulars, Schedule A–D arithmetic/chainage continuity checks, and BOQ/Excel formula audits *before any AI model is invoked*.
3. **Pure-Rust Local AI + Programmatic Citation Verifier:**
   - **Vision OCR:** `PP-OCRv4-Mobile` (`det`, `cls`, `rec` ONNX via pure-Rust `tract-onnx`)
   - **Dense RAG Embeddings:** `BAAI/bge-small-en-v1.5` (FP32 ONNX via `tract-onnx`) + SQLite FTS5 RRF
   - **Gated Local LLM:** QLoRA fine-tuned `Qwen2.5-1.5B-Instruct` (`Q4_K_M` GGUF via pure-Rust `candle`, trained on leak-free synthetic DPR splits `kaggle/train_synthetic.jsonl` & `val_synthetic.jsonl`, `eval_loss = 0.03317`) — every draft must pass the **Programmatic Citation Verifier Gate** (SQLite clause existence, `>= 85%` quote faithfulness, and strict numeric whitelist).
4. **Windows 7 SP1 x64 Portable Runtime:** Compiled with `VC-LTL5` + `YY-Thunks` (`6.01` PE subsystem), importing only `kernel32.dll`, `ntdll.dll`, `WS2_32.dll`, and `msvcrt.dll` — **zero external/cloud APIs** and **zero C++ AI runtime DLLs**.

---

## 2. Verified Benchmark (`NH-753B` 15-File / 650-Page Held-Out Sample)
- **Workspace Tests (`cargo test --workspace`):** `14/14` passed (`0` failed), including deterministic fault-injection & zero-false-positive harnesses in `dpr-rules` and citation-verifier tests in `dpr-rag-llm`.
- **Ingested:** `15` files, `650` pages, `266` chainage segments, `122` structures, `201` BOQ items, `1,373` Excel formula errors, `523` design parameters.
- **Vision (`PP-OCRv4-Mobile` ONNX):** Analyzed rendered drawing/scanned pages (`avg_text_density = 0.0156`).
- **Observations:** `65` (`4` Critical, `60` Major, `1` Minor, `0` Advisory) in **`~91s`** on CPU.
- **Citation Verifier Gate:** `verified=3, rejected_fallback=0`.

---

## 3. Repository Structure & Hackathon Deliverables

| Deliverable | Path in Repository | Description |
|---|---|---|
| **Deliverable 1 — Concept Note** | [`docs/Concept_Note_NHAI_DPR_Validator.pdf`](docs/Concept_Note_NHAI_DPR_Validator.pdf) | Engineering & Deterministic-First pitch for Chief Highway Engineers |
| **Deliverable 2 — Working Prototype** | [`nhai-dpr-reviewer/`](nhai-dpr-reviewer/) & [GitHub Releases](https://github.com/Aravkataria/DRISHTI/releases) | 8-crate Rust workspace (`dpr-core`, `dpr-ingest`, `dpr-vision`, `dpr-kg`, `dpr-rules`, `dpr-rag-llm`, `dpr-hitl`, `dpr-cli`) + demo videos (`demo1.mp4`, `demo2.mp4`) |
| **Deliverable 3 — Sample Outputs** | [`sample_outputs/`](sample_outputs/) | Verified `NH-753B` exports: `review_observations.xlsx`, `review_observations.csv`, `review_report.json`, `appraisal_report.md`, `appraisal_report.html`, `crops/*.png` |
| **Deliverable 4 — Technical Docs** | [`docs/Technical_Documentation_DRISHTI.pdf`](docs/Technical_Documentation_DRISHTI.pdf) | Architecture, scalability/reliability evidence, CPU UX, & NHAI dashboard/export mapping |
| **Presentation Deck** | [`docs/DRISHTI_NHAI_Hackathon_8.0.pptx`](docs/DRISHTI_NHAI_Hackathon_8.0.pptx) | 7-slide widescreen hackathon pitch deck |

---

## 4. Quick Start

### Option A — Prebuilt Portable Release (Recommended for Evaluators)
1. Download `nhai-dpr-reviewer-win7-lite.zip` (and optionally `qwen2.5-1.5b-instruct-q4_k_m.gguf` into `models/`) from **[GitHub Releases](https://github.com/Aravkataria/DRISHTI/releases)**.
2. Extract anywhere and double-click `launch_silent.vbs` (zero console flash) or `launch_review.bat` to open the live progress bar & HITL workbench at `http://127.0.0.1:8080`.

### Option B — Build & Run from Source
```powershell
git clone https://github.com/Aravkataria/DRISHTI.git
cd DRISHTI\nhai-dpr-reviewer
cargo test --workspace
cargo build --release -p dpr-cli

# CLI-only audit (deterministic rules work out of the box with 0 external weights):
.\target\release\dpr-cli.exe audit --input "C:\path\to\dpr_folder" --out ..\sample_outputs --enable-llm

# Or launch with live localhost progress bar & HITL workbench:
.\target\release\dpr-cli.exe audit --input "C:\path\to\dpr_folder" --out ..\sample_outputs --enable-llm --serve 127.0.0.1:8080
```
*(Optional: drop `pdfium.dll` next to the `.exe` for PDF page rendering, and place ONNX/GGUF weights in `models/` for local Vision OCR, dense BGE embeddings, and Qwen2.5 synthesis.)*
