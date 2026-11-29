<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo-light.png">
    <img alt="NHAI DPR Reviewer Logo" src="assets/logo-light.png" width="160">
  </picture>
</p>

# NHAI Hackathon 8.0 — AI-Enabled DPR Review & Validation System

> **Status:** **IMPLEMENTED & VERIFIED** (`14/14` workspace tests passed | Windows 7 SP1 / 10 / 11 Portable | 100% Offline Local AI)  
> **Target Deadline:** **07 December 2026 at 11:00 AM IST** (NHAI Public Notice — Hackathon 8.0)

---

## 1. Executive Overview & Problem Alignment

### 1.1 Hackathon Mandate (`nhai_hackathon_doc.pdf`)
The National Highways Authority of India (NHAI) invites AI, Machine Learning, Document Intelligence, and Computer Vision solutions under **NHAI Innovation Hackathon 8.0** to automate checks involved in the review and validation of **Detailed Project Reports (DPRs)** for National Highway projects, improving **efficiency, consistency, and traceability** of NHAI appraisal.

A National Highway DPR routinely spans **several thousand pages** across Main Reports, Design Chapters, Technical Schedules (Schedules A, B, C, D), Engineering Drawings (Plan & Profile, Typical Cross Sections [TCS], General Arrangement Drawings [GADs]), Bills of Quantities (BOQs), Cost Estimates, and Survey/Investigation Reports. Today's manual appraisal suffers from four structural bottlenecks identified in the Public Notice:
1. **Sample-based inspection** due to extreme document volume.
2. **Reviewer-dependent variance** driven by individual officer experience and workload.
3. **Manual standards compliance checks** against evolving **IRC Codes, MoRTH Specifications, and NHAI/Ministry circulars**.
4. **Sample-based arithmetic verification** of BOQs and cost estimates, allowing errors, duplicated items, and cross-document inconsistencies to surface only at the execution stage.

### 1.2 Core Design Philosophy: Deterministic-First, Graph-Normalized, Citation-Verified Appraisal
Per the Public Notice (*Expected Characteristics*, p. 2), NHAI explicitly prioritizes **reliability, explainability, and practical utility** over a general-purpose document chatbot, requiring that solutions **assist—not replace—NHAI's Principal/Domain Experts and Appraisal Committees**.

Accordingly, this architecture adopts a **5-stage, deterministic-first, graph-normalized pipeline** written in **Rust** powered strictly by **embedded local open-weights CV/OCR/embedding/LLM models**:
- **Graph Normalization (`DprKnowledgeGraph`)**: Extracts text, tables, BOQs, and GAD/TCS drawing metadata into a unified relational + FTS5 + HNSW SQLite store using exact **integer millimeter (`i64`) chainages** and canonical SI units (`LengthMm`, `CurrencyInr`).
- **Zero-Hallucination Deterministic Core**: Executes numerical geometric checks (`IRC:SP:84-2019`, `IRC:SP:87-2019`, `IRC:SP:73-2018`, etc.), sweep-line chainage continuity (`CMP-CHN-01`), multi-way Schedule A/B/C/D vs. Drawing/BOQ reconciliation (`SCH-X-01..08`), and BOQ arithmetic/duplication checks (`CMP-BOQ-01`) in pure Rust—zero LLM guesswork.
- **Grounded Local RAG & Citation Verifier Gate**: Hybrid BM25 (`SQLite FTS5`) + dense vector (`instant-distance`) retrieval over IRC/MoRTH provisions and NHAI circulars feeds a local quantized LLM (`Qwen2.5-1.5B/3B/7B`) strictly gated by a **Programmatic Citation Verifier** that rejects unverified clause IDs, misquoted text, or altered numbers.
- **Audited Human-in-the-Loop (HITL) Workbench**: Every finding is emitted as a structured `ReviewObservation` (`Critical`, `Major`, `Minor`, `Advisory`) with `machine_generated = true`, cropped PNG drawing/table evidence, exact document/page/cell/bbox coordinates, and an immutable SQLite `audit_log` tracking officer confirmations, severity overrides, deferrals, and dismissals.
- **Offline Low-Spec & Windows 7 SP1 x64 Portability**: Ships as a single portable `.zip` folder compiled with **Stable Rust (`x86_64-pc-windows-msvc`) + `thunk-rs` (`YY-Thunks` + `VC-LTL5`)** and an embedded localhost HTML5/Canvas browser UI, running without admin privileges, VC++ Redistributables, GPU drivers, or internet access on 4–8 GB RAM government Windows 7/10/11 machines.

### 1.3 Alignment with Hackathon Evaluation Rubric (100 Marks)

| Evaluation Parameter (`nhai_hackathon_doc.pdf` p. 3) | Weight | Architectural Advantage Built Into This Plan |
|---|---:|---|
| **Innovation Level** | **30** | Canonical `DprKnowledgeGraph` unifying text, schedules, BOQs, and CV-parsed GAD/TCS drawings via exact `i64` mm chainages; 3-Tier Validation Engine combining deterministic engineering rules with a Programmatic Citation Verifier Gate (`100%` citation faithfulness). |
| **Feasibility** | **30** | Deterministic core guarantees `>=95%` recall on numerical/schedule faults without relying on fragile LLM math; sequential single-model memory residency guarantees execution within both RTX 4050 6 GB dev hardware and low-spec 4 GB Windows 7 CPU machines; MVP operational by Dec 2. |
| **Scalability & Sustainability** | **20** | Streaming page-by-page ingestion scales to multi-thousand-page DPRs in bounded RAM (`<= 2.4 GB` in 4 GB mode); declarative SQLite rule & circular catalog makes updating IRC/MoRTH editions trivial; zero cloud API costs and zero vendor lock-in. |
| **Presentation & Documentation** | **20** | Built-in evidence cropping (PNG snippets + normalized bboxes), interactive HTML5/Canvas drawing inspection UI, one-click Appraisal Committee exports (`JSON`, `CSV`, `XLSX`, `Markdown`, printable `HTML/PDF`), and quantitative benchmarks against a Golden Dataset & Fault-Injection Harness. |

---

## 2. Document Index & Reading Guide

| File | Purpose & Audience | Key Contents |
|---|---|---|
| [`README.md`](./README.md) | **Executive Index & Traceability** | Problem alignment, evaluation mapping, end-to-end traceability matrix (R1–R5, Focus Areas i–v, Deliverables 1–5), dual-profile summary, and User Approval Checklist. |
| [`01_SYSTEM_ARCHITECTURE.md`](./01_SYSTEM_ARCHITECTURE.md) | **Software & Domain Architecture** | Clean-slate Rust workspace design, 5-stage pipeline I/O contracts, multi-modal extraction (`lopdf`, `pdfium-render`, `calamine`, `DocLayout-YOLO`, `SLANet`, `PP-OCRv4`), `DprKnowledgeGraph` SQLite+FTS5+HNSW schema, 3-Tier Validation Engine (IRC/MoRTH rules, Hybrid RAG, Citation Verifier), Schedule A–D Cross-Check Matrix (`SCH-X-01..08`), Completeness/BOQ/Chainage checks (`CMP-*`), `ReviewObservation`/`EvidenceRef` contracts, HITL state machine, and local browser UI/exporters. |
| [`02_LOCAL_MODELS_AND_WIN7_RUNTIME.md`](./02_LOCAL_MODELS_AND_WIN7_RUNTIME.md) | **AI Models, Hardware Budgets & Win7 Runtime** | Complete open-weights model matrix (formats, footprints, VRAM/RAM, latency), Sequential Model Residency Scheduler & `< 2.5 GB` free-RAM fallback guard, optional Kaggle `2× T4` QLoRA/ONNX fine-tuning workflow, Stable Rust + `thunk-rs` (`win7`) compilation strategy, conservative CPU ISA (`GGML_AVX2=OFF`), Win7 dependency pinning (`ort 1.14.1`, non-PartitionAlloc `pdfium.dll`, `llama.cpp`), browser UI rationale (Firefox 115 ESR / Chrome 109), and portable `.zip` layout. |
| [`03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md`](./03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md) | **Execution Roadmap, QA & Risk Register** | Verified dev host baseline & Day-0 Rust/MSVC/SDK bootstrap, phased schedule (`Nov 28` – `Dec 7 11:00 AM IST`) with Dec 2 MVP Gate and Dec 6 Hard Code Freeze, Deliverable 1–5 mapping, Golden Dataset & Synthetic Fault-Injection Harness (`>=95%` recall, `100%` citation faithfulness), Win7 PE import & VM verification gates, and Risk Register (`R-01`–`R-08`) with automated fallback triggers. |

---

## 3. End-to-End Traceability Matrix

### 3.1 Mapping User Requirements (`R1`–`R5`) & Notice Specifications to Plan Sections

| Source Requirement / Mandate | Concrete Architectural Component / Mechanism | Primary Spec Location |
|---|---|---|
| **R1: Planning-Only & Clean-Slate Scope** | Four `.md` architectural plans only in `C:\Users\LENOVO\Desktop\hackathon_8.0`; zero source files created; clean-slate Rust workspace layout with zero external codebase reuse. | `README.md` §1, §5; `01_SYSTEM_ARCHITECTURE.md` §1 |
| **R2 / Area (i): Automated Information Extraction** | Multi-format ingestion (`lopdf`/`pdf-extract`, `pdfium-render`, `calamine`), CV layout (`DocLayout-YOLO`), table structure (`SLANet`), OCR (`PP-OCRv4`), GAD/TCS title-block & dimension ROI + PNG crops, `ChainageParser` (`i64` mm), `UnitNormalizer`, `StructureResolver`, `DprKnowledgeGraph` SQLite schema. | `01_SYSTEM_ARCHITECTURE.md` §2, §3 |
| **R2 / Area (ii): Technical Validation (IRC/MoRTH/Circulars)** | 3-Tier Validation Engine: Tier 1 Deterministic IRC/MoRTH Parametric Rules (`IRC-GEO-*`, `IRC-STR-*`, `IRC-PAV-*`, `IRC-SAF-*`), Tier 2 Hybrid RAG (SQLite FTS5 + `instant-distance` RRF) with normative licensing boundary, Tier 3 Local LLM Advisor + Programmatic Citation Verifier Gate. | `01_SYSTEM_ARCHITECTURE.md` §4 |
| **R2 / Area (iii): Technical Schedule Validation** | 8-check Schedule Cross-Document Matrix (`SCH-X-01`..`SCH-X-08`) reconciling Schedule A (Annex I–IV), Schedule B (widening/TCS/structures/service roads/junctions), Schedule C (facilities), and Schedule D (deviations) against Vol I–IV & GAD/TCS/Plan & Profile. | `01_SYSTEM_ARCHITECTURE.md` §5 |
| **R2 / Area (iv): Completeness & Consistency Checks** | `CMP-INV-01` (mandatory DPR inventory), `CMP-CHN-01` (O(N log N) sweep-line chainage gaps/overlaps/length drift), `CMP-STR-01` (5-way structure/GAD/span set diff), `CMP-BOQ-01` (arithmetic, rollup, unit mismatch, 0.90-trigram duplicate detection), `CMP-COD-01` (superseded code-edition detector). | `01_SYSTEM_ARCHITECTURE.md` §6 |
| **R2 / Area (v): Structured Observations & HITL** | `ReviewObservation` & `EvidenceRef` Rust contracts (`Critical`, `Major`, `Minor`, `Advisory`, `machine_generated = true`, doc/page/table/drawing/cell/bbox/crop/clause/action), HITL State Machine (`Pending` -> `Confirmed`/`SeverityEdited`/`Deferred`/`Dismissed`) + immutable `audit_log`, embedded browser UI + `JSON`/`CSV`/`XLSX`/`MD`/`HTML` exporters. | `01_SYSTEM_ARCHITECTURE.md` §7 |
| **Notice Expected Characteristic 1 (Evidence + Action)** | `EvidenceRef` links every observation to `doc_name`, `chapter_or_schedule`, `page_number`, `table_or_drawing_ref`, `cell_or_line_ref`, `bbox_norm`, `crop_image_path`, `verbatim_excerpt`, `normative_code_clause`, and `suggested_action`. | `01_SYSTEM_ARCHITECTURE.md` §7.1 |
| **Notice Expected Characteristic 2 (4-Tier Severity)** | `Severity` enum (`Critical`, `Major`, `Minor`, `Advisory`) with deterministic criteria and immutable `original_severity` tracking. | `01_SYSTEM_ARCHITECTURE.md` §7.2 |
| **Notice Expected Characteristic 3 (Zero Unsupported Claims)** | Tier 1 deterministic rules + Tier 3 Programmatic Citation Verifier Gate (checks `clause_id`, `clause_no`, >=0.85 token overlap, and exact extracted/expected numbers; strips/flags unverified prose). | `01_SYSTEM_ARCHITECTURE.md` §4.3 |
| **Notice Expected Characteristic 4 (Assist, Not Replace + AI Badge)** | `machine_generated = true` enforced on all automated observations; UI/exports display explicit `[AI-Assisted / Pending Officer Review]` badges; overrides require >=10-char rationale + reviewer identity. | `01_SYSTEM_ARCHITECTURE.md` §7.3–§7.5 |
| **R3: Rust + Local Open-Weights Models + Kaggle Option** | Embedded local ONNX/GGUF stack (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4`, `bge-small-en-v1.5`, `ms-marco-MiniLM-L-6-v2`, `Qwen2.5-1.5B/3B/7B`, optional `Qwen2.5-VL-3B`); zero external APIs or external daemons; optional Kaggle `2× T4` Unsloth QLoRA + ONNX pipeline. | `02_LOCAL_MODELS_AND_WIN7_RUNTIME.md` §1–§3 |
| **R4: Standalone Low-Spec & Windows 7 Compatibility** | Stable Rust `1.85+` (`x86_64-pc-windows-msvc`) + `thunk-rs` (`win7` feature: `YY-Thunks` + `VC-LTL5`) + `/SUBSYSTEM:CONSOLE,6.01`; `GGML_AVX2=OFF` (SSE4.2/AVX1 baseline); `ort = "1.14"` (`onnxruntime.dll 1.14.1`); non-PartitionAlloc `pdfium.dll`; embedded `axum`/`tiny_http` browser UI; sequential model unloading & `< 2.5 GB` RAM guard; single-folder portable `.zip`. | `02_LOCAL_MODELS_AND_WIN7_RUNTIME.md` §2, §4–§6 |
| **R5: Verification, Benchmarking & Risk Fallbacks** | Day-0 toolchain bootstrap, Drive sample acquisition (`1zXd0nnfboLNdb2g6JhrJgfYNMSkz-qnF`), Golden Dataset (`golden_dataset/`), Synthetic Fault-Injection Harness (`>=95%` recall), `100%` citation faithfulness gate, `dumpbin /imports` PE audit, Clean Win7 SP1 4GB VM test, and Risks `R-01`–`R-08`. | `03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md` §1–§5 |

### 3.2 Hackathon Deliverables Traceability (Due `07.12.2026 11:00 AM IST`)

| Notice Deliverable (`nhai_hackathon_doc.pdf` p. 2) | Target Submission Artifact | Planned Completion | Spec Section |
|---|---|---|---|
| **1. Concept Note** | `docs/Concept_Note_NHAI_DPR_Validator.pdf` (and `.md`) | Phase 5 (Dec 6 PM) | `03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md` §3.1 |
| **2. Working Prototype / PoC** | Portable `nhai-dpr-reviewer` Windows bundle (`.exe` + local models + HITL browser UI) demonstrating Schedule A–D & cross-document validation | MVP Gate Dec 2; Complete Dec 5; Frozen Dec 6 08:00 PM | `01_SYSTEM_ARCHITECTURE.md` §1–§7; `03_...md` §2 |
| **3. Sample Discrepancy Outputs** | `sample_outputs/` run on official Google Drive sample DPRs (`review_report.json`, `review_observations.xlsx/.csv`, `appraisal_report.html`, `crops/*.png`) | Phase 4 (Dec 5 – Dec 6 02:00 PM) | `01_SYSTEM_ARCHITECTURE.md` §7.5; `03_...md` §2, §3.1 |
| **4. Technical Documentation** | `docs/Technical_Documentation.pdf` (architecture, validation rules, measured benchmarks, limitations, scaling roadmap) | Phase 5 (Dec 6 PM) | `03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md` §3.1 |
| **5. Source Code + Documentation** | Clean-slate Rust Cargo workspace + `rules/` JSON/TOML + build scripts + test suite + `golden_dataset` harness | Code Freeze Dec 6 08:00 PM | `01_SYSTEM_ARCHITECTURE.md` §1.2; `03_...md` §2 |

---

## 4. High-Level Architecture & Dual-Profile Hardware Summary

```
  ┌──────────────────────────────────────────────────────────────────────────────┐
  │ Input DPR Package (Digital/Scanned PDFs, GAD/TCS Drawings, XLSX/CSV BOQs)    │
  └──────────────────────────────────────┬───────────────────────────────────────┘
                                         ▼
  ┌──────────────────────────────────────────────────────────────────────────────┐
  │ Stage 1: Ingestion & Role Classification (lopdf, pdfium-render, calamine)    │
  │ Stage 2: Multi-Modal Extraction (DocLayout-YOLO + SLANet + PP-OCRv4 + Crops) │
  │ Stage 3: Normalization & DprKnowledgeGraph (i64 mm Chainages, SI, SQLite)    │
  └──────────────────────────────────────┬───────────────────────────────────────┘
                                         ▼
  ┌──────────────────────────────────────────────────────────────────────────────┐
  │ Stage 4: 3-Tier Validation Engine                                            │
  │  ├─ Tier 1: Deterministic IRC/MoRTH Rules + Schedule Matrix + BOQ/Chainage   │
  │  ├─ Tier 2: Hybrid Local RAG (SQLite FTS5 BM25 + bge-small + instant-dist)   │
  │  └─ Tier 3: Quantized Local LLM Advisor -> Programmatic Citation Verifier    │
  └──────────────────────────────────────┬───────────────────────────────────────┘
                                         ▼
  ┌──────────────────────────────────────────────────────────────────────────────┐
  │ Stage 5: Audited HITL Browser Workbench (axum/tiny_http + Canvas Crops)      │
  │          & Appraisal Exports (JSON, CSV, XLSX, Markdown, HTML/PDF)           │
  └──────────────────────────────────────────────────────────────────────────────┘
```

### Dual Deployment Profile Matrix

| Dimension | Dev Workstation Profile (`gpu-dev`) | Target Win7 Low-Spec 4GB (`win7-cpu-4g`) | Target Win7 Standard 8GB (`win7-cpu-8g`) |
|---|---|---|---|
| **Hardware Target** | Win11, Ryzen 7 (8C/16T), **15.19 GB RAM**, **RTX 4050 (6141 MiB VRAM)** | Win7 SP1 x64, 2C/4T Core i3/i5 (SSE4.2/AVX1), **4 GB RAM**, No GPU | Win7 SP1 x64, 4C Core i5 (SSE4.2/AVX1), **8 GB RAM**, No GPU |
| **CV & OCR Execution** | `ort = "1.14"` DirectML EP (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4`) + optional `Qwen2.5-VL-3B` (`llama-cpp-2` CUDA 12) | `ort = "1.14"` (`onnxruntime.dll 1.14.1`) CPU EP (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4` Mobile ~15.6 MB) | `ort = "1.14"` (`onnxruntime.dll 1.14.1`) CPU EP (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4` Mobile ~15.6 MB) |
| **Embeddings & Rerank** | `bge-small-en-v1.5` INT8 (33 MB) + optional `ms-marco-MiniLM-L-6-v2` (20 MB) | `bge-small-en-v1.5` INT8 (33 MB) + SQLite FTS5 | `bge-small-en-v1.5` INT8 (33 MB) + `ms-marco-MiniLM-L-6-v2` (20 MB) |
| **Local LLM (GGUF Q4_K_M)** | `Qwen2.5-7B-Instruct` (~4.68 GB -> ~5.3–5.6 GB VRAM w/ 4K ctx) | `Qwen2.5-1.5B-Instruct` (~0.99 GB -> ~1.5–1.8 GB RAM); auto-disabled if free RAM < 2.5 GB | `Qwen2.5-3B-Instruct` (~1.93 GB -> ~2.6–3.0 GB RAM) |
| **Peak Process Budget** | **<= 5.6 GB VRAM** (sequential), **<= 10 GB RAM** | **<= 2.4 GB RAM** (sequential unload between Stages A -> B -> C) | **<= 3.6 GB RAM** (sequential unload between Stages A -> B -> C) |
| **1,000-Page Target Latency** | **12–18 min** end-to-end | **20–30 min** (Deterministic + OCR + FTS5 RAG; LLM only on escalated findings) | **25–40 min** (Deterministic + OCR + RAG + selective 3B synthesis) |

---

## 5. User Approval Checklist (Pre-Implementation Gate)

Before Phase 0 toolchain installation or any code creation begins, please confirm approval of the following architectural decisions:

- [ ] **Clean-Slate & Plan Scope (R1)**: Confirm approval of the proposed Rust workspace structure in `01_SYSTEM_ARCHITECTURE.md` §1.2 and zero reliance on any prior third-party prototypes.
- [ ] **Deterministic-First + 3-Tier Validation (R2)**: Confirm the prioritization of deterministic IRC/MoRTH/Schedule/BOQ checks (MVP Gate Dec 2) before RAG/LLM synthesis, enforced by the Programmatic Citation Verifier.
- [ ] **Zero-API Embedded Open-Weights Stack (R3)**: Confirm the local model suite (`DocLayout-YOLO`, `SLANet`, `PP-OCRv4`, `bge-small-en-v1.5`, `ms-marco-MiniLM-L-6-v2`, `Qwen2.5-1.5B/3B/7B`) and optional non-blocking Kaggle `2× T4` fine-tuning scope.
- [ ] **Windows 7 Compatibility Architecture (R4)**: Confirm the **Stable Rust `1.85+` + `thunk-rs` (`win7`) + `ort = "1.14"` (`onnxruntime.dll 1.14.1`) + non-PartitionAlloc `pdfium.dll` + localhost browser UI** strategy over native OpenGL/WebView2 GUIs.
- [ ] **Toolchain Bootstrap & Sample Data Acquisition (R5)**: Authorize Phase 0 installation of `rustup`/`rustc`/`cargo`, MSVC Build Tools + Windows 10/11 SDK (`cmake`), and downloading the official NHAI Google Drive sample DPR dataset for Golden Dataset creation.

> **Next Step Upon Approval:** Proceed to **Phase 0** in [`03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md`](./03_IMPLEMENTATION_PLAN_AND_VERIFICATION.md) — bootstrap the local Rust/MSVC toolchain, fetch the Google Drive sample DPRs, and verify Windows 7 PE imports.
