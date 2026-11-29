# 03 — Phased Implementation Plan, Verification & Risk Strategy

> **Document Scope:** Execution roadmap from **28 Nov 2026** to final submission on **07 Dec 2026 at 11:00 AM IST**, covering Day-0 toolchain bootstrap, phased milestones, Hackathon Deliverables 1–5, Golden Dataset & Synthetic Fault-Injection verification, Windows 7 binary/VM gates, and Technical Risk Register `R-01`–`R-08` (Requirements **R2**, **R4**, **R5**).

---

## 1. Verified Dev Machine Baseline & Day-0 Toolchain Bootstrap

### 1.1 Audited Local Host Snapshot (`2026-11-28`)
Direct host probing confirmed the following hardware and software state on the development workstation:
- **OS**: Microsoft Windows 11 Home Single Language (`10.0.26300`, 64-bit)
- **CPU**: AMD Ryzen 7 170 (`8` cores, `16` logical processors)
- **System RAM**: **`15.19 GB`**
- **GPU**: **NVIDIA GeForce RTX 4050 Laptop GPU** — **`6141 MiB`** (~6 GB VRAM via `nvidia-smi`, Driver `617.42`; note WMI `AdapterRAM` overflows at 4 GB, so VRAM budgets use `6141 MiB` / `~5.5 GB` usable after OS overhead)
- **Disk (`C:`)**: `147.23 GB` free
- **Installed Dev Tools**: `git 2.56.0`, Python Launcher `py` (Python `3.14` default, `3.15.2`; note bare `python` hits MS Store alias), `uv 0.13.7`
- **Missing Critical Toolchain (Must Be Installed in Phase 0)**:
  - `rustup`, `rustc`, `cargo` — **NOT installed**
  - Visual Studio Build Tools / `vswhere.exe` / `cl.exe` — **NOT installed**
  - Windows 10/11 SDK (`C:\Program Files (x86)\Windows Kits\10`) — **NOT installed**
  - `cmake`, `clang` — **NOT installed**

### 1.2 Day-0 Bootstrap Checklist (First 3 Hours of Phase 0)
1. **Install Visual Studio 2022 Build Tools** (Desktop development with C++ workload: `MSVC v143` x64/x86 build tools, **Windows 10/11 SDK**, and **C++ CMake tools**; optional CUDA 12.x Toolkit reserved strictly for `gpu-dev` `llama-cpp-2 --features cuda` builds, while ONNX CV/OCR/embeddings on `gpu-dev` use pinned `ort = "1.14"` with **DirectML EP** since ORT 1.14.1 CUDA EP targets CUDA 11.8/cuDNN 8).
2. **Install Rustup & Stable Rust `1.85+`**: Install `x86_64-pc-windows-msvc` default toolchain via `rustup-init.exe`.
3. **Verify Win7 Linker & Thunk Prototype**: Create minimal hello-world smoke test with `thunk-rs = { version = "0.3.5", features = ["win7"] }` and `/SUBSYSTEM:CONSOLE,6.01`, then run `dumpbin /imports` to confirm **zero Win8+ DLL/symbol imports** (`api-ms-win-core-synch-l1-2-0.dll` / `WaitOnAddress`, `CreateFile2`, `SetThreadDescription`, `api-ms-win-crt-*`) before building workspace crates.
4. **Download & Cache Local Models**: Fetch `DocLayout-YOLO`, `SLANet`, `PP-OCRv4` Mobile, `bge-small-en-v1.5` INT8, `ms-marco-MiniLM-L-6-v2` INT8, `Qwen2.5-1.5B-Instruct` Q4_K_M, `Qwen2.5-3B-Instruct` Q4_K_M, and `Qwen2.5-7B-Instruct` Q4_K_M into `./models/` and verify SHA-256 checksums.

---

## 2. Phased Implementation Roadmap (`28.11.2026` – `07.12.2026 11:00 AM IST`)

Total remaining window is **~8.5 days** with **no interim deadlines** in `nhai_hackathon_doc.pdf`. The schedule enforces an **MVP Guarantee Gate on Dec 2** and a **Hard Code Freeze on Dec 6 at 08:00 PM IST** (15 hours before deadline).

| Phase | Window (IST) | Duration | Engineering Scope & Exit Criteria | Risk Buffer / Cutline |
|---|---|---|---|---|
| **Phase 0: Bootstrap & Sample DPR Acquisition** | Nov 28 PM – Nov 29 12:00 PM | 0.5 day | Complete Day-0 Rust/MSVC/SDK/CMake bootstrap & `thunk-rs` Win7 import check; download & catalog official NHAI sample DPRs from `https://drive.google.com/drive/folders/1zXd0nnfboLNdb2g6JhrJgfYNMSkz-qnF?usp=drive_link`; initialize clean-slate Cargo workspace; curate normative IRC/MoRTH threshold catalog (`rules/`) & public NHAI circulars. | If Drive bundle exceeds `10 GB`, prioritize 1 complete end-to-end sample project (Vol I + Schedules A–D + GADs + BOQ) first. |
| **Phase 1: Extraction & `DprKnowledgeGraph` (`Area i`)** | Nov 29 12:00 PM – Nov 30 Night | 1.5 days | Implement `dpr-ingest` (`lopdf`, `pdfium-render` non-PartitionAlloc, `calamine` `.xlsx`/`.csv`), `dpr-vision` (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4`, GAD/TCS title-block & dimension ROI + PNG crop exporter), and `dpr-kg` (`ChainageParser` `i64` mm, `UnitNormalizer`, `StructureResolver`, SQLite `dpr_kg.sqlite`). | If GAD CV box detector lags on messy scans, fall back to title-block corner heuristic + OCR regex + raw crop attachment (`Advisory` review). |
| **Phase 2: Deterministic Rules & Schedule Cross-Checker (`Areas ii–iv`)** | Dec 1 AM – Dec 2 Night | 2.0 days | Implement `dpr-rules`: Tier 1 IRC/MoRTH rules (`IRC-GEO-*`, `IRC-STR-*`, `IRC-PAV-*`, `IRC-SAF-*`), Schedule A–D Cross-Check Matrix (`SCH-X-01..08`), Completeness (`CMP-INV-01`), Superseded Code Editions (`CMP-COD-01`), Sweep-Line Chainage (`CMP-CHN-01`), Structure Reconciliation (`CMP-STR-01`), and BOQ Arithmetic/Duplicate (`CMP-BOQ-01`). | **MVP GUARANTEE GATE (Dec 2 Night):** CLI runs end-to-end on real sample DPRs and emits verified `Critical`/`Major`/`Minor`/`Advisory` `JSON`/`CSV` outputs with `EvidenceRef`s. |
| **Phase 3: Hybrid RAG, Grounded LLM, HITL UI & Optional Kaggle (`Areas ii, v`)** | Dec 3 AM – Dec 4 Night | 2.0 days | Implement `dpr-rag-llm`: SQLite FTS5 + `bge-small` + `instant-distance` RRF + `ms-marco-MiniLM` rerank, `llama-cpp-2` GGUF advisor, and **Programmatic Citation Verifier Gate**. Build `dpr-hitl`: HITL state machine, immutable `audit_log`, embedded `axum`/`tiny_http` Canvas UI, and `JSON`/`CSV`/`XLSX`/`MD`/`HTML` exporters. *Optional:* Run Kaggle `2× T4` QLoRA/ONNX fine-tuning strictly if Phase 1 OCR/table eval shows `< 80%` F1. | If CPU LLM latency exceeds budget or Kaggle runs long, ship deterministic + verbatim FTS5 RAG templates (zero degradation to Core Areas i, iii, iv). |
| **Phase 4: Integration, Benchmarks, Win7 Packaging & Sample Outputs** | Dec 5 AM – Dec 6 02:00 PM | 1.25 days | Construct `golden_dataset/` from Drive DPRs; execute Synthetic Fault-Injection Harness & benchmarks; verify `dumpbin /imports` & clean Win7 SP1 x64 4 GB VM smoke test; package standalone portable `.zip`; generate final `sample_outputs/` on official sample DPRs. | **HARD CODE FREEZE: Dec 6 08:00 PM IST.** Only docs/packaging adjustments permitted afterward. |
| **Phase 5: Concept Note, Docs, Demo & Submission** | Dec 6 02:00 PM – Dec 7 09:00 AM | 0.75 day | Author Concept Note (`Deliverable 1`) & Technical Documentation (`Deliverable 4` with real measured benchmarks & limitations); record PoC walkthrough demo (`Deliverable 2`); verify clean-machine `.zip` extraction; submit via NHAI portal (`https://hackathon.nhai.org/Hackathon/`) before **07.12.2026 11:00 AM IST**. | **2-hour upload & verification buffer** (`09:00–11:00 AM Dec 7`). |

---

## 3. Deliverable & Golden Dataset Verification Plan

### 3.1 Mapping to All 5 Mandatory Hackathon Deliverables (`nhai_hackathon_doc.pdf` p. 2)
1. **Concept Note**: Problem framing, deterministic-first + RAG+CV+OCR methodology, zero-API local stack, Win7 portability, and NHAI appraisal workflow (`docs/Concept_Note_NHAI_DPR_Validator.pdf`).
2. **Working Prototype / PoC**: Portable `nhai-dpr-reviewer` Windows application demonstrating end-to-end **technical schedule validation (`SCH-X-01..08`) and cross-document consistency checking (`CMP-*`)** via CLI and interactive HITL browser workbench.
3. **Sample Discrepancy Outputs**: Real findings extracted from the official Google Drive sample DPRs (`sample_outputs/review_report.json`, `review_observations.xlsx`, `appraisal_report.html`, `crops/*.png`) linking every observation to exact source document, chapter/schedule, page, table/drawing ref, extracted value, normative clause, and suggested action.
4. **Technical Documentation**: System architecture, `DprKnowledgeGraph` schema, 3-Tier validation logic, measured Golden Dataset & Fault-Injection benchmarks, known limitations, and scaling roadmap (`docs/Technical_Documentation.pdf`).
5. **Source Code + Docs**: Complete clean-slate Rust Cargo workspace, `rules/` definitions, build scripts (`build.rs` Win7 thunking), automated test suites, and normative corpus builder instructions.

### 3.2 Golden Dataset Construction (Post-Drive Acquisition in Phase 0/4)
- **Stratified Sampling**: Catalog all Drive folders/PDFs/spreadsheets by `DprDocumentRole`. Select 20–30 representative pages covering Vol I Salient Features, Schedule A/B/C/D tables, 5–10 GAD/TCS drawings (both vector and scanned), and 5–10 BOQ pages.
- **Ground-Truth Files (`golden_dataset/`)**:
  - `golden_tables.json`: Cell-level ground truth for Schedule B & BOQ TEDS/F1 evaluation.
  - `golden_gads.json`: Expected `structure_id`, `chainage_mm`, `span_config`, `vert_clearance_m`, `hfl_m`.
  - `golden_discrepancies.json`: Expert-verified real discrepancies discovered in the official sample DPRs plus controlled seeded mutations.

### 3.3 Stage-by-Stage Verification & Quantitative Pass Gates

| Verification Gate | Test Method & Tooling | Mandatory Pass Criteria |
|---|---|---|
| **Normalization Units & Invariants** | `cargo test` + `proptest` on `ChainageParser` (50+ Indian formats), `UnitNormalizer`, `StructureResolver`, and span parser (`3×30m` -> `90.0 m`) | **100% pass**; zero IEEE-754 float precision drift on `i64` mm intervals. |
| **OCR & Table Extraction** | Golden page evaluation (`golden_tables.json`) across digital and scanned pages | Digital text **exact**; Clean scan CER `<= 5%` (degraded scan `<= 12%`), WER `<= 15%`; Table cell F1 `>= 0.85` (**TEDS `>= 0.82`**). |
| **GAD / TCS CV Extractor** | Evaluation against `golden_gads.json` + visual inspection of `crops/*.png` | Key fields (`chainage`, `spans`, `vert_clearance`) **F1 `>= 0.85`** on clean drawings; **100%** crop bounding boxes aligned. |
| **Synthetic Fault-Injection Harness** | Automated mutator injecting 5 fault classes into clean `DprKnowledgeGraph` fixtures: (1) Chainage gaps/overlaps/length drift, (2) VUP `5.5->4.9 m` / curve `200 m`, (3) Sch B `3×25m` vs GAD `2×30m` + missing GAD, (4) BOQ `qty*rate` / unit `Cum->Sqm` / duplicate trigrams, (5) `IRC:112-2020 -> IRC:21-2000` | **0% false positives** on clean synthetic DPRs; **Recall `>= 95%`**, **Precision `>= 90%`**, **F1 `>= 0.92`** across deterministic & cross-check suites. |
| **RAG + LLM Citation Verifier Gate** | Adversarial test suite prompting LLM to invent non-existent `IRC` clauses or alter extracted numbers | **100% Citation Faithfulness** (`0` unverified clauses or altered numbers pass the programmatic verifier gate); `100%` valid JSON or safe deterministic fallback. |
| **HITL State Machine & Audit** | SQLite integration tests attempting status override with `< 10` char comment, or `UPDATE`/`DELETE` on `audit_log` | **100% invalid transitions & audit mutations rejected** by Rust handlers and SQLite triggers. |
| **PE Import Audit (Win7 Build Gate)** | Run `dumpbin /imports` on `nhai-dpr-reviewer.exe`, `onnxruntime.dll`, and `pdfium.dll` | **Zero** Win8+ DLL/symbol imports (`api-ms-win-core-synch-l1-2-0.dll` / `WaitOnAddress`, `CreateFile2`, `SetThreadDescription`, `CreateFileMappingFromApp`, `VirtualAlloc2`, or external `api-ms-win-crt-*` imports). |
| **Clean Win7 SP1 x64 VM Smoke Test** | Boot offline **Win7 SP1 x64 VM** (`4 GB RAM`, AVX2 disabled, no VC++ Redistributable, Firefox 115 ESR / Chrome 109); run 50-page DPR + GADs | Zero crash (`0xC000001D` / missing DLL); **Peak Working Set `<= 2.4 GB`**; Canvas GAD crops render cleanly in browser. |
| **End-to-End 1,000-Page Latency & Memory** | Benchmark full pipeline on Dev RTX 4050 (`gpu-dev`) and Target Win7 (`win7-cpu-4g` / `8g`) | **Dev RTX 4050**: `<= 12–18 min`, Peak VRAM `<= 5.6 GB`, RAM `<= 10 GB`. **Win7 4 GB CPU**: `<= 20–30 min` (Det+OCR+FTS5), Peak RAM `<= 2.4 GB`. **Win7 8 GB CPU**: Peak RAM `<= 3.6 GB`. |

---

## 4. Technical Risk Register & Automated Fallbacks (`R-01`–`R-08`)

| Risk ID | Risk Description | Trigger Condition | Concrete Mitigation & Automated Fallback |
|---|---|---|---|
| **R-01** | **Degraded / Skewed / Low-DPI Scanned GADs (`< 150 DPI`)** | Mean OCR confidence `< 0.55` or title-block regex/CV parser fails | Apply adaptive deskew + CLAHE contrast enhancement + `2×` Lanczos upscaling strictly on title-block ROI; if confidence remains `< 0.55`, emit `Advisory` (`OCR_LOW_CONFIDENCE`) with raw PNG crop attached for HITL officer inspection—never guess dimensions. |
| **R-02** | **Non-Standard / Merged-Cell Consultant Tables** | `SLANet` table header heuristic fails or column count fluctuates per row | Fall back to horizontal/vertical line-clustering + row-wise regex key-value extraction (`Chainage + StructureKind + Span`); tag extracted rows with `conf < 0.75` for HITL verification. |
| **R-03** | **Tight 4 GB / 8 GB RAM & CPU Latency Ceilings on Win7** | `ullAvailPhys < 2.5 GB` or per-page latency `> 5 s` | Enforce streaming page rasterization (`<= 4` pages LRU) and strict Stage A -> B -> C model unloading; automatically switch to **Deterministic + FTS5 RAG Profile** (bypassing LLM) when free RAM `< 2.5 GB`. |
| **R-04** | **LLM JSON Parse Failure or Hallucinated Citation** | Invalid JSON after 1 grammar-constrained retry, or Citation Verifier rejects `> 0` assertions | Bounded 1× retry; on failure, never block pipeline—strip unverified LLM prose, stamp `[CITATION_VERIFICATION_FAILED]`, and emit Tier 1 deterministic finding + top-3 verbatim FTS5 normative chunks. |
| **R-05** | **PDFium / ONNX Runtime / `llama.cpp` Win7 DLL Edge Cases** | `dumpbin /imports` or Win7 SP1 VM reports missing Win8+ API or `0xC000001D` | **ORT**: Pin `ort = "1.14"` + `onnxruntime.dll 1.14.1` (fallback `tract-onnx` for `PP-OCRv4`). **PDFium**: Use `bblanchon/pdfium-binaries` without PartitionAlloc (fallback `hayro`). **`llama.cpp`**: Compile `GGML_AVX2=OFF` + `thunk-rs` (fallback `candle` pure-Rust GGUF). |
| **R-06** | **Offline Win7 Host Has Only IE11 / AppLocker Browser Block** | Firefox 115 ESR / Chrome 109 / Edge 109 absent and portable browser blocked | Bundle optional portable `Firefox 115 ESR` on distribution media; if AppLocker blocks unsigned external browsers, build/launch optional `slint` (`SoftwareRenderer`) pure-CPU native queue viewer fallback. |
| **R-07** | **Kaggle Fine-Tuning Quota or Time Overrun** | Kaggle `2× T4` 30 hr/week quota exhausted or training slips past Day 4 | Kaggle fine-tuning is **strictly optional** (Phase 3 add-on). Base pipeline ships with pre-trained open-weights models (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4`, `Qwen2.5`) + deterministic IRC/MoRTH rules + curated RAG index. |
| **R-08** | **Google Drive Sample DPR Format Heterogeneity** | Drive folder contains unexpected `.xlsx`, `.docx`, CAD `.dxf`, or nested ZIP archives | Phase 0 Day-1 script immediately inventories all Drive extensions; `dpr-ingest` includes native Rust `.xlsx`/`.csv` (`calamine`) alongside PDF/image adapters, and `.docx` XML text/table extraction can be added in `< 2 hours` if detected in Phase 0. |

---

## 5. Final Readiness Sign-Off Criteria

Implementation begins only after user approval of `README.md` §5 Checklist. Once approved:
1. Execute **Phase 0 Day-0 Toolchain Bootstrap** and verify `thunk-rs` Win7 PE imports immediately.
2. Download and inventory the official Google Drive sample DPR bundle before writing extraction adapters.
3. Hit the **Dec 2 MVP Guarantee Gate** (Deterministic + Schedule Cross-Checker) four full days prior to the **07 December 2026 11:00 AM IST** NHAI Hackathon 8.0 submission deadline.
