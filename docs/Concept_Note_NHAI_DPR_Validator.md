# Concept Note — NHAI DPR Scrutiny & Validation Engine (`nhai-dpr-reviewer`)

**Event:** NHAI Innovation Hackathon 8.0  
**Problem Statement:** AI-enabled solutions for automating checks involved in the review and validation of Detailed Project Reports (DPRs) for National Highway projects  
**Target Submission:** 07 December 2026, 11:00 AM IST  

---

## 1. Problem Context
National Highway DPR submissions span hundreds to thousands of pages across Main Reports (Vol I), Geometric & Pavement Design Reports (Vol II), Technical Schedules (Schedules A, B, C, and D), Engineering Drawings (Plan & Profile, Typical Cross Sections, General Arrangement Drawings), Bills of Quantities (BOQs) & Cost Estimates, and Traffic/Survey Reports.

Manual scrutiny faces four systemic bottlenecks highlighted in the NHAI Public Notice:
1. High submission volume forces sample-based rather than exhaustive checks.
2. Observation depth and consistency vary by reviewer workload and experience.
3. Compliance with evolving IRC Codes, MoRTH Specifications, and NHAI/Ministry policy circulars requires continuous cross-referencing.
4. Arithmetic, duplicate-item, and cross-schedule errors often go undetected until contract execution.

---

## 2. Proposed Solution & Methodology: Neuro-Symbolic ("AI Extracts, Deterministic Code Audits")
Rather than building a general-purpose document chatbot prone to arithmetic mistakes or ungrounded claims, **`nhai-dpr-reviewer`** implements a **5-stage, deterministic-first, graph-normalized Rust pipeline** powered strictly by **100% offline, zero-API local open-weights models**:

1. **Stage 1 — Streaming Multi-Modal Ingestion (`dpr-ingest`):**
   - Native digital PDFs, multi-hundred-megabyte vector CAD atlases (`Plan & Profile`, `Road Furniture`, `TCS`), scanned pages, and `.xlsx` BOQ / Curve Report workbooks are classified by role (`DprDocumentRole`) and ingested in bounded memory via `pdfium.dll` + `lopdf` + `calamine`.
2. **Stage 2 — CV Layout, OCR & Drawing Extraction (`dpr-vision`):**
   - Digital-first routing skips heavy OCR on native text pages while applying `PP-OCRv4` Mobile ONNX and GAD/TCS title-block & dimension parsers on scanned pages/drawings, generating PNG evidence crops (`crops/*.png`).
3. **Stage 3 — Canonical `DprKnowledgeGraph` (`dpr-kg`):**
   - Normalizes Indian highway chainages into exact **integer millimeters (`i64`)** (eliminating floating-point drift), preserves `Design` vs. `Existing` chainage bases, normalizes SI/INR units, and stores unified entities in a local **SQLite + FTS5** database.
4. **Stage 4 — 3-Tier Validation Engine (`dpr-rules` + `dpr-rag-llm`):**
   - **Tier 1 (Zero-Hallucination Deterministic Core):** Evaluates IRC/MoRTH geometric & structural thresholds (`IRC:SP:84-2019`, `IRC:SP:87-2019`, `IRC:37-2018`), `O(N log N)` sweep-line chainage continuity, Schedule A–D cross-document reconciliation (`SCH-X-01..08`), superseded code editions, Excel formula errors (`#REF!`, `#VALUE!`, `#N/A`, `#DIV/0!`), BOQ arithmetic, and trigram duplicate detection.
   - **Tier 2 (Hybrid Local RAG):** Combines SQLite `FTS5` BM25 lexical retrieval with dense similarity via Reciprocal Rank Fusion over indexed IRC/MoRTH provisions and NHAI circulars.
   - **Tier 3 (In-Process Local LLM Advisor + Programmatic Citation Verifier Gate):** Uses quantized `Qwen2.5-1.5B-Instruct` (`Q4_K_M` GGUF via pure-Rust `candle`) on escalated findings, strictly gated by a **Programmatic Citation Verifier** that rejects hallucinated clause IDs, misquotes (`< 85%` token overlap), or altered numbers.
5. **Stage 5 — Audited Human-in-the-Loop (HITL) Workbench (`dpr-hitl`):**
   - Every finding carries `machine_generated = true`, severity (`Critical`, `Major`, `Minor`, `Advisory`), source citations, and suggested compliance actions.
   - Officers triage findings via an interactive **Linear Chainage Strip Map** & browser table (`tiny_http`), backed by an append-only SQLite `audit_log` and one-click exports (`JSON`, `CSV`, `XLSX`, `Markdown`, printable `HTML`).

---

## 3. Technology Stack & Government Office Readiness
- **Language & Core:** Clean-slate 8-crate **Rust** workspace (`dpr-core`, `dpr-ingest`, `dpr-vision`, `dpr-kg`, `dpr-rules`, `dpr-rag-llm`, `dpr-hitl`, `dpr-cli`).
- **Zero External APIs:** 100% offline on-premise execution—confidential DPRs and tender estimates never leave NHAI machines.
- **Windows 7 SP1 & Low-Spec Portability:** Compiled with Stable Rust + `thunk-rs` (`YY-Thunks` + `VC-LTL5` + `/SUBSYSTEM:CONSOLE,6.01`) and pure-Rust `candle`/`tiny_http` browser UI, eliminating VC++ Redistributables, GPU/OpenGL driver dependencies, and Win8+ API breaks on 4–8 GB RAM legacy office desktops.

---

## 4. Intended Application in NHAI Appraisal
Designed to assist NHAI's DPR Cell, Regional Offices, Principal/Domain Experts, and Appraisal Committees as a standardized first-pass pre-scrutiny tool—delivering reproducible, clause-cited deficiency matrices and appraisal workbooks within seconds to minutes while keeping final statutory authority strictly with NHAI officers.
