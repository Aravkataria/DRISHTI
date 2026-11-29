# Technical Documentation — `nhai-dpr-reviewer` (NHAI Hackathon 8.0)

**Target Submission:** 07 December 2026, 11:00 AM IST  
**Source Workspace:** `nhai-dpr-reviewer/` (Clean-Slate 8-Crate Rust Workspace)  
**Portable Release Bundle:** `dist/nhai-dpr-reviewer-win7-x64/`

---

## 1. System Architecture
The system implements a **5-stage, deterministic-first, graph-normalized pipeline** across 8 modular Rust crates:
1. `dpr-core`: Canonical domain types — `ChainageParser` (`i64` integer millimeter representation eliminating float precision drift), `UnitNormalizer`, `StructureResolver`, `ReviewObservation`, `EvidenceRef`, and HITL state-transition guards.
2. `dpr-ingest`: Role-based file discovery (`DprDocumentRole`), streaming PDF ingestion via `pdfium.dll` (`pdfium-render`, with `lopdf` fallback), native `.xlsx` parsing via `calamine` (extracting BOQ rows, Excel formula errors, Curve Report `HCR` radii, and `Lane Configuration` TCS lengths), Schedule B/C/D extractors, and PNG drawing preview export (`crops/*.png`).
3. `dpr-vision`: `GadTitleBlockParser`, title-block ROI geometry heuristics, and local `PP-OCRv4` Mobile ONNX discovery.
4. `dpr-kg`: Local SQLite `DprKnowledgeGraph` (`dpr_kg.sqlite`) storing `documents`, `pages`, `chainage_segments`, `structures`, `boq_items`, `design_params`, `normative_clauses` (+ `FTS5` virtual table), `observations`, `evidence_links`, `hitl_reviews`, and append-only `audit_log` protected by `BEFORE UPDATE` / `BEFORE DELETE` `RAISE(ABORT)` SQLite triggers.
5. `dpr-rules`: Deterministic rule & cross-document checks (`CMP-INV-01`, `CMP-COD-01`, `CMP-CHN-01`, `CMP-BOQ-01`, `SCH-X-01`, `SCH-X-04`, `SCH-X-07`, `SCH-X-08`, `IRC-GEO-001/005`, `IRC-STR-001/002`, Schedule B vs. GAD span reconciliation).
6. `dpr-rag-llm`: Hybrid `FTS5` + similarity Reciprocal Rank Fusion (RRF) retrieval + in-process pure-Rust `candle` (`quantized_qwen2`) local advisor over `qwen2.5-1.5b-instruct-q4_k_m.gguf`, enforced by the **Programmatic Citation Verifier Gate** (rejecting invented `clause_id`s, `< 85%` quote overlap, or unverified numeric quantities).
7. `dpr-hitl`: Multi-format appraisal exporters (`review_report.json`, `review_observations.csv`, `review_observations.xlsx`, `appraisal_report.md`, standalone `appraisal_report.html` with Linear Chainage Strip Map) and a synchronous `tiny_http` HITL triage server (`--serve`).
8. `dpr-cli`: Portable CLI orchestrator (`audit`, `search-clause`) with `thunk-rs` (`win7`) PE build integration.

---

## 2. Measured Verification & Sample DPR (`NH-753B`) Results

### 2.1 Automated Unit & Fault-Injection Suite
- **`cargo test --workspace`**: **11 / 11 unit tests passed** across `dpr-core` (3), `dpr-kg` (2), `dpr-rules` (2 — including 0 false positives on clean synthetic DPRs and 100% detection across 5 injected fault classes), `dpr-rag-llm` (1 — verifying Citation Verifier rejection of fabricated clauses and altered numbers), `dpr-vision` (1), `dpr-ingest` (1), and `dpr-hitl` (1).

### 2.2 End-to-End Benchmark on Official NHAI `NH-753B` Sample DPR
Tested on Windows 11 host (AMD Ryzen 7, 15.19 GB RAM) using the Windows 7-targeted CPU release binary:
- **Dataset Scope:** All **15 files** (`650` PDF pages across Main Report, Pavement Report, Traffic Survey, Schedules A–D, TCS Schedule, `NH 753B TCS`, `355 MB` Plan & Profile, `280 MB` Road Furniture Drawing; plus `74`-sheet Cost Estimate `.xlsx`, `10`-sheet Curve Reports `.xlsx`, `.pptx`, `.kmz`).
- **Extraction Totals:** `266` chainage segments, `122` structures, `201` BOQ items, `523` design parameters, `1,373` spreadsheet formula error cells, `8` rendered drawing PNG previews (`crops/*.png`).
- **Observed Discrepancies (`65` total: `4` Critical, `60` Major, `1` Minor):**
  - **4 Critical:** Horizontal curve radii `230.0 m < 250 m` IRC:SP:84 absolute minimum (`Curve Reports NH-753B.xlsx` `HCR`).
  - **Major:** Sub-desirable `360.0 m < 400 m` curve radii outside Schedule D; mixed `Existing Ch 150+250` inside `Schedule B` Design Chainage Minor Bridge table (`p.40`); missing GAD/ESIA document roles; grouped spreadsheet formula errors (`#REF!`, `#N/A`, `#VALUE!`, `#DIV/0!`) across BOQ & Curve sheets; potential duplicate BOQ items.
  - **Minor:** `Schedule D` Annexure-II total length arithmetic mismatch (`24760.0 m` declared vs. `24756.0 m` sum of 14 speed-deviation intervals, `p.11`).
- **Measured End-to-End Runtime:**
  - **Deterministic + Hybrid FTS5 RAG + PDFium PNG Crops (15 files / 650 pages):** **17.41 s**
  - **With in-process `Qwen2.5-1.5B-Instruct` Q4_K_M (`--enable-llm --llm-max-findings 3`):** **319.11 s** (`3 / 3` LLM drafts passed the Programmatic Citation Verifier Gate against `10` seeded normative clauses, including `IRC:SP:84-2019 Clause 2.9`).

### 2.3 Windows 7 SP1 x64 Portable Binary Audit (`dumpbin`)
Compiled via Stable Rust + `thunk-rs` (`win7`: `YY-Thunks` + `VC-LTL5` + `/SUBSYSTEM:CONSOLE,6.01`):
- **`nhai-dpr-reviewer.exe` PE headers:** `6.01 operating system version`, `6.01 subsystem version`
- **`nhai-dpr-reviewer.exe` DLL imports:** `kernel32.dll`, `ntdll.dll`, `WS2_32.dll`, `msvcrt.dll` **only** (zero `WaitOnAddress`, zero `VCRUNTIME140.dll`, zero `api-ms-win-crt-*`).
- **`pdfium.dll` DLL imports:** `KERNEL32.dll`, `ADVAPI32.dll`, `GDI32.dll`, `USER32.dll` **only**.
- **Note on `onnxruntime.dll 1.14.1`:** Auditing `onnxruntime.dll` revealed `CreateFile2` and `VCRUNTIME140.dll` imports; accordingly, pure-Rust `candle` handles local LLM execution on Windows 7 without requiring VC++ Redistributables, while `onnxruntime.dll` remains optional for Windows 10/11 hosts.

---

## 3. Known Limitations & Scaling Roadmap
1. **Scanned-Only Drawings:** When PDFs lack embedded CAD/vector text, accuracy depends on scan DPI (`>= 200 DPI` recommended) and `PP-OCRv4` execution; low-confidence regions (`< 0.55`) are flagged for officer visual inspection with rendered PNG crops rather than guessed.
2. **Copyrighted Standards Corpus:** Full copyrighted IRC/MoRTH texts are not redistributed; organizations import licensed PDFs locally into `normative_clauses` via SQLite ingestion.
3. **Optional Kaggle Fine-Tuning:** `kaggle/finetune_qwen25_dpr_qlora.py` provides a ready Unsloth `2× T4` QLoRA recipe to adapt `Qwen2.5-1.5B/3B` further on project-specific DPR schedules and export drop-in `Q4_K_M` GGUF weights.
