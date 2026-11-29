# 01 — System Architecture & Domain Pipeline Specification

> **Document Scope:** Design specification only (no code files generated). Defines the clean-slate Rust workspace layout, 5-stage pipeline contracts, canonical `DprKnowledgeGraph` schema, 3-Tier Validation Engine, Schedule A–D cross-checking matrix, Completeness/Consistency checks, and HITL Workbench/Exporters covering NHAI Hackathon 8.0 Focus Areas **(i)–(v)**.

---

## 1. Clean-Slate Rust Workspace Design

### 1.1 Architectural Principles
1. **100% Clean-Slate Modularity**: Every crate has a single responsibility, explicit trait/struct boundaries, and zero external SaaS/cloud or external daemon dependencies.
2. **Deterministic-First Core**: Quantitative engineering validation (chainage intervals, IRC geometric limits, Schedule A–D reconciliation, BOQ arithmetic) never delegates math or equality checks to an LLM.
3. **Strict Profile Isolation**: Hardware-dependent acceleration (`gpu-dev` vs `win7-cpu`) sits behind trait abstractions inside `dpr-vision` (CV/OCR execution providers) and `dpr-rag-llm` (embedding/rerank providers and GGUF LLM backends), allowing the exact same core, ingestion, validation, graph, and HITL crates to compile cleanly for both RTX 4050 development and Windows 7 SP1 CPU deployment.
4. **Streaming Bounded Memory**: Large multi-thousand-page DPR PDFs are processed page-by-page into SQLite and disk-backed PNG crop caches, never materialized as full-document bitmap arrays in RAM.

### 1.2 Planned Cargo Workspace Layout (Design Specification Only)

> *Note: The directory tree below documents the planned post-approval workspace layout; no `.rs` or `Cargo.toml` files exist during the planning phase.*

```text
nhai-dpr-reviewer/                    # Planned Rust workspace root
├── Cargo.toml                        # Workspace manifest (profiles: win7-cpu, gpu-dev)
├── build.rs                          # thunk-rs ("win7") + /SUBSYSTEM:CONSOLE,6.01 linker flags
├── crates/
│   ├── dpr-core/                     # Canonical types: EvidenceRef, ReviewObservation, Severity,
│   │                                 #   ChainageInterval (i64 mm), UnitNormalizer, StructureKind
│   ├── dpr-ingest/                   # Stage 1: File discovery, PDF digital/scan classifier,
│   │                                 #   lopdf/pdf-extract, pdfium-render wrapper, calamine (.xlsx/.csv)
│   ├── dpr-vision/                   # Stage 2: ONNX CV & OCR wrappers (DocLayout-YOLO, SLANet,
│   │                                 #   PP-OCRv4), GAD/TCS title-block ROI & callout linker, PNG crops
│   ├── dpr-kg/                       # Stage 3: Normalization (ChainageParser, StructureResolver),
│   │                                 #   SQLite DprKnowledgeGraph, FTS5 + instant-distance HNSW store
│   ├── dpr-rules/                    # Stage 4A-4D: Tier 1 IRC/MoRTH rules, Schedule A-D matrix
│   │                                 #   (SCH-X-01..08), Completeness/BOQ/Chainage checks (CMP-*)
│   ├── dpr-rag-llm/                  # Stage 4E: Tier 2 Hybrid RAG (FTS5 + BGE + MiniLM RRF),
│   │                                 #   Tier 3 llama-cpp-2 GGUF advisor + Citation Verifier Gate
│   ├── dpr-hitl/                     # Stage 5: HITL state machine, immutable audit_log,
│   │                                 #   axum/tiny_http + rust-embed Canvas UI, JSON/CSV/XLSX/MD/HTML export
│   └── dpr-cli/                      # Orchestrator binary: CLI subcommands, sequential RAM scheduler
├── rules/                            # Versioned declarative IRC/MoRTH threshold catalogs & circulars
├── models/                           # Local ONNX & GGUF weights (not committed to git)
└── golden_dataset/                   # Annotated sample DPR benchmarks & synthetic fault-injection fixtures
```

---

## 2. End-to-End 5-Stage Pipeline Architecture & I/O Contracts

```text
Input DPR Bundle (PDFs [digital + scanned], GAD/TCS Sheets, XLSX/CSV BOQs, Survey Reports)
   │
   ▼  STAGE 1: Ingestion & Role Classification (`dpr-ingest`)
   │  Contract Out: `DocumentManifest`, `PageStreamSpec`, `DprDocumentRole`
   ▼  STAGE 2: Multi-Modal Extraction (`dpr-ingest` + `dpr-vision`)
   │  Contract Out: `Vec<RawTextBlock>`, `Vec<ExtractedTable>`, `Vec<DrawingAnnotation>`, `crops/*.png`
   ▼  STAGE 3: Domain Normalization & Knowledge Graph Builder (`dpr-kg`)
   │  Contract Out: Persistent `dpr_kg.sqlite` (`DprKnowledgeGraph`) + FTS5/HNSW normative & doc index
   ▼  STAGE 4: 3-Tier Validation Engine (`dpr-rules` + `dpr-rag-llm`)
   │  ├─ 4A: Completeness & Outdated Code Edition (`CMP-INV-01`, `CMP-COD-01`)
   │  ├─ 4B: Chainage Sweep-Line, Structure Set-Diff & BOQ Arithmetic (`CMP-CHN-01`, `CMP-STR-01`, `CMP-BOQ-01`)
   │  ├─ 4C: Deterministic IRC/MoRTH Parametric Rules (`IRC-GEO-*`, `IRC-STR-*`, `IRC-PAV-*`, `IRC-SAF-*`)
   │  ├─ 4D: Schedule A/B/C/D Cross-Document Matrix (`SCH-X-01..08`)
   │  └─ 4E: Local Hybrid RAG + Grounded LLM Advisor + Programmatic Citation Verifier Gate
   │  Contract Out: `Vec<ReviewObservation>` (all `machine_generated = true`) + `Vec<EvidenceRef>`
   ▼  STAGE 5: HITL Appraisal & Export Engine (`dpr-hitl`)
      Contract Out: Audited `hitl_reviews` + `audit_log` -> `review_report.json`, `.csv`, `.xlsx`, `.md`, `.html`
```

### Stage Boundary Data Contracts

| Stage | Input Contract | Processing Guarantees | Output Contract |
|---|---|---|---|
| **Stage 1** | `PathBuf` to DPR project folder or ZIP archive | SHA-256 deduplication; per-page text density probe (`chars/page`); digital vs. scanned routing; role classification via filename, TOC, and Page 1–3 headers | `DocumentManifest { project_id, docs: Vec<DocumentMeta> }` where each `DocumentMeta` carries `DprDocumentRole`, `page_count`, `is_scanned`, and `source_format` (`PdfDigital`, `PdfScanned`, `PdfHybrid`, `Xlsx`, `Csv`, `RasterImage`) |
| **Stage 2** | `DocumentMeta` + streaming page rasterizer (`150–200 DPI` default, `300 DPI` ROI zoom on title blocks) | Layout regions (`DocLayout-YOLO`), table grids/HTML-structure (`SLANet`), OCR lines (`PP-OCRv4`), native Excel sheets (`calamine`), cropped PNG evidence (`crops/<doc_id>_p<page>_<id>.png`) | `PageExtractionBatch { text_blocks, tables, drawing_annotations, title_blocks, mean_ocr_conf }` |
| **Stage 3** | `PageExtractionBatch` stream | Exact `ChainageParser` (`i64` mm + `ChainageBasis`), `UnitNormalizer` (SI + INR), `StructureResolver` (50 m spatial + fuzzy ID merge), transactional SQLite commits | Populated `dpr_kg.sqlite` (`documents`, `pages`, `extracted_tables`, `chainage_segments`, `structures`, `boq_items`, `design_params`) |
| **Stage 4** | `dpr_kg.sqlite` + `normative_clauses` DB/HNSW index | Sequential Stage C model residency; Tier 1 deterministic checks run first (`100%` recall focus); Tier 2/3 RAG+LLM gated by Citation Verifier | `Vec<ReviewObservation>` persisted to `observations` and `evidence_links` |
| **Stage 5** | `observations`, `evidence_links`, `crops/*.png` | Local HTTP HITL workbench; state transition guards (`>=10 char` rationale for overrides); immutable `audit_log` | Interactive web UI + `review_report.json`, `review_observations.csv`, `review_observations.xlsx`, `appraisal_report.md`, `appraisal_report.html` |

---

## 3. Focus Area (i): Automated Multi-Modal Extraction & `DprKnowledgeGraph`

### 3.1 Multi-Format Ingestion Adapters
- **Digital-Native PDFs (`lopdf` / `pdf-extract`)**: Extracts character streams, font sizes/headings, and exact vector text coordinates (`x0, y0, x1, y1`) with zero DLL overhead and near-instant throughput (`>200 pages/sec`). Digital PDFs with embedded vector CAD drawings (Plan & Profile, GADs) expose crisp dimension strings directly in the PDF text object stream when mapped by coordinate bounding boxes.
- **Scanned / Raster PDFs (`pdfium-render` + non-PartitionAlloc `pdfium.dll`)**: Any page with `< 40` extractable Unicode characters or non-embedded glyph fonts triggers `pdfium-render` streaming rasterization at `200 DPI` (and `300 DPI` re-render strictly on detected title-block / dense-table ROIs) using a bounded LRU page cache (max 4 pages in RAM).
- **Spreadsheets (`calamine` + `csv`)**: Many NHAI consultants supply BOQs, Rate Analyses, and Schedule B/C tables in `.xlsx` or `.csv` alongside PDFs. Direct native parsing via `calamine` yields `100%` exact cell boundaries, formulas/values, and column headers without OCR errors.
- **Document Role Taxonomy (`DprDocumentRole`)**:
  - `MainReportVol1`: Salient features, executive summary, project length, alignment & cost overview.
  - `DesignReportVol2`: Geometric, pavement (`IRC:37`/`IRC:58`), hydrology, bridge/geotech, and Road Safety Audit (`IRC:SP:88`) chapters.
  - `ScheduleA`: Annex-I (existing carriageway/structures/RoW), Annex-II (RoW handover), Annex-III (alignment/FRL), Annex-IV (clearances).
  - `ScheduleB`: Scope of widening, TCS schedule, bypasses, MJB/MNB/VUP/LVUP/SVUP/ROB/culverts, service roads, junctions.
  - `ScheduleC`: Project facilities (toll plazas, truck lay-bys, bus bays, rest areas, ATMS, lighting, rainwater harvesting).
  - `ScheduleD`: Specifications & Standards, applicable IRC/MoRTH list, and approved deviations.
  - `DrawingGad`, `DrawingTcs`, `DrawingPlanProfile`: Vol III engineering atlas sheets.
  - `BoqCostEstimate`: Vol IV Bills of Quantities, Abstract of Cost, and Rate Analysis.
  - `EsiaClearance`: Vol V Environmental & Social Impact Assessment (ESIA), forest/wildlife/CRZ clearance summaries.
  - `SurveyInvestigation`: Traffic/axle load, CBR/soil, quarry, and hydrological reports.

### 3.2 CV Layout, Table Structure, OCR & GAD/TCS Pipeline
1. **Layout Detection (`DocLayout-YOLO`, `DocStructBench`, `imgsz=1024`)**: Segments each rendered page into semantic regions: `Title`, `PlainText`, `Table`, `TableCaption`, `Figure` (drawings/GADs), `Header`, `Footer`.
2. **Table Structure & Cell Alignment (`SLANet`)**: Runs exclusively on `Table` bounding boxes to predict HTML table skeleton tags (`<tr>`, `<td>`, `rowspan`, `colspan`) and cell bounding boxes, preserving multi-row headers and merged cells common in Schedule B and BOQ sheets.
3. **OCR Engine (`PaddleOCR PP-OCRv4` Mobile)**: Executes `det -> cls (orientation) -> rec` on text regions and `SLANet` cell bboxes. For digital PDFs, `lopdf` spans inside each `SLANet` cell bbox replace OCR directly while retaining the exact cell geometry.
4. **GAD & TCS Drawing Analyzer**:
   - **Title Block ROI Detector**: Combines `DocLayout-YOLO` box proposals with bottom-right / right-strip geometric heuristics (`x >= 0.62`, `y >= 0.72` or right `22%` strip) to isolate the drawing title block. Extracts `drawing_no`, `revision`, `sheet_no`, `structure_type`, `chainage_mm`, `span_arrangement_raw` (`(\d+)\s*[xX×]\s*(\d+(?:\.\d+)?)\s*m?` -> `num_spans`, `span_lengths_m`, `total_length_m`), `carriageway_width_m`, `vertical_clearance_m`, `hfl_m`, `frl_m`, and `skew_deg`.
   - **Viewport Callout Linker**: Associates OCR callouts inside the drawing viewport (`5.50 m MIN. VERTICAL CLEARANCE`, `HFL 142.350`, `2 x 12.0 m`, `CL 1.5%`, `CW 2x7.0m`) to nearby dimension lines and saves high-clarity PNG crops (`crops/<doc_id>_p<page>_<id>.png`) for `EvidenceRef`.

### 3.3 Domain Normalization (`ChainageParser`, `UnitNormalizer`, `StructureResolver`)
- **`ChainageParser` (Exact `i64` Millimeters)**:
  - Parses Indian highway notations: `Km 12+450`, `KM. 012+450.50`, `Ch: 12.450`, `12/450`, `12+450`, `from Km 10+000 to Km 15+200`, `10.000 - 15.200`.
  - Stores `chainage_mm: i64` (`Km 12+450` -> `12_450_000`) to eliminate IEEE-754 floating-point drift during interval overlaps/joins.
  - Attaches `ChainageBasis` (`Design` | `Existing` | `Unspecified`) and flags mixed bases lacking a chainage equation table.
  - Intervals store `ChainageInterval { start_mm: i64, end_mm: i64, side: HighwaySide (LHS | RHS | Both | Median | Centerline) }`.
- **`UnitNormalizer` (Canonical SI & INR)**:
  - `m`, `mtr`, `Mtr.`, `RM` -> `LengthM` / `LengthMm(i64)`; `sqm`, `sq.m`, `m2` -> `AreaSqm`; `cum`, `cu.m`, `m3` -> `VolumeCum`; `Nos`, `No.`, `Each` -> `Count`; `MT`, `Tonne`, `kg` -> `MassKg`; `Cr.`/`Crore` -> `* 10_000_000 INR`; `Lakhs`/`Lacs` -> `* 100_000 INR`.
- **`StructureResolver` (Canonical Entity Merging)**:
  - Classifies `StructureKind`: `MajorBridge` (`total_len_m > 60.0`), `MinorBridge` (`6.0 < total_len_m <= 60.0`), `CulvertBox`, `CulvertPipe`, `CulvertSlab` (`<= 6.0 m`), `VUP`, `LVUP`, `SVUP`, `PUP`, `CUP`, `Flyover`, `ROB`, `RUB`, `Overpass`, `Interchange`, `TollPlaza`.
  - Resolves cross-document mentions (e.g., `"MJB-1"`, `"Major Bridge No. 1"`, `"Br. @ Km 14+200"` in Vol I, Schedule B, GAD, and BOQ) into a single `canonical_key` using `(StructureKind, chainage_mm ± 50_000 mm)` + normalized label similarity.

### 3.4 Canonical SQLite `DprKnowledgeGraph` Schema (`dpr_kg.sqlite`)

> *Relational + FTS5 + HNSW design specification; executed in `rusqlite` (`bundled` + `fts5`) paired with `instant-distance` HNSW.*

| Table Name | Primary & Foreign Keys | Core Columns | Purpose |
|---|---|---|---|
| `documents` | `doc_id` (PK) | `filename, sha256, role, page_count, is_scanned, ingested_at` | Inventory & hash deduplication |
| `pages` | `page_id` (PK), `doc_id` (FK) | `page_no, ocr_used, mean_ocr_conf, text_content` | Full page provenance & quality tracking |
| `extracted_tables` | `table_id` (PK), `doc_id` (FK) | `page_no, caption, header_json, rows_json, conf` | Preserved raw table cells for audit |
| `chainage_segments` | `seg_id` (PK), `doc_id` (FK) | `source_role, basis, start_mm, end_mm, lane_config, tcs_type, side, terrain, design_speed_kmh, carriageway_w_m, paved_shoulder_w_m, median_w_m, row_w_m, page_no, raw_text` | Normalized alignment, TCS & cross-section segments |
| `structures` | `struct_id` (PK), `doc_id` (FK) | `canonical_key, source_role, kind, struct_label, center_mm, start_mm, end_mm, span_config, num_spans, total_len_m, deck_width_m, vert_clearance_m, hfl_m, frl_m, skew_deg, page_no, drawing_no, bbox_json, crop_path` | Unified structure records across Reports, Schedules, GADs |
| `boq_items` | `boq_id` (PK), `doc_id` (FK) | `item_no, morth_clause, description, unit, qty, rate_inr, amount_inr, computed_amount_inr, section, page_no` | Line-level BOQ & Cost Estimate ledger |
| `design_params` | `param_id` (PK), `doc_id` (FK) | `source_role, param_name, value_num, value_text, unit, chainage_mm, code_ref_cited, page_no` | Geometric, pavement, geotech & safety parameters |
| `normative_clauses` | `clause_id` (PK) | `code_name, edition_year, is_superseded, superseded_by, clause_no, title, full_text, effective_date` | Authoritative IRC/MoRTH/NHAI clause store (+ `normative_clauses_fts` FTS5 virtual table + `instant-distance` HNSW index) |
| `observations` | `obs_id` (PK) | `focus_area, severity, original_severity, title, description, chainage_start_mm, chainage_end_mm, extracted_val, expected_val, code_clause, suggested_action, confidence, provenance_json, hitl_status, machine_generated, created_at` | All findings (`machine_generated` constrained `= 1`) |
| `evidence_links` | `evidence_id` (PK), `obs_id` (FK), `doc_id` (FK) | `page_no, table_or_drawing_ref, cell_ref, bbox_json, crop_path, excerpt, chainage_mm` | Multi-document evidence pointers & PNG crops |
| `hitl_reviews` | `review_id` (PK), `obs_id` (FK) | `reviewer_name, reviewer_role, prev_status, new_status, prev_severity, new_severity, comment, reviewed_at` | Officer sign-off & override rationale (`min 10 chars` when edited/dismissed/deferred) |
| `audit_log` | `seq_id` (PK AI) | `event_type, entity_id, actor, payload_json, timestamp_utc` | Append-only audit log (SQLite `BEFORE UPDATE`/`BEFORE DELETE` triggers `RAISE(ABORT)`) |

---

## 4. Focus Area (ii): 3-Tier Technical Validation Engine

### 4.1 Tier 1 — Deterministic IRC / MoRTH Parametric Rule Engine
Pure Rust functions evaluate `chainage_segments`, `structures`, `design_params`, and `Schedule D` deviations with **zero hallucination** (`confidence = 1.0` when input OCR confidence `>= 0.75`):

| Rule ID | Parameter Checked | Governing Standards | Deterministic Condition / Threshold | Default Severity |
|---|---|---|---|---|
| `IRC-GEO-001` | Design Speed vs. Terrain | `IRC:SP:84-2019`, `IRC:SP:87-2019`, `IRC:SP:73-2018` | Plain/Rolling: Ruling `100 km/h`, Min `80 km/h`; Mountainous/Steep: `60 / 40 km/h` | `Critical` (< abs min); `Major` (< ruling w/o Sch D deviation) |
| `IRC-GEO-002` | Carriageway Width | `IRC:SP:73-2018`, `IRC:SP:84-2019`, `IRC:SP:87-2019` | `3.5 m/lane` (`7.0 m` 2L, `2×7.0 m` 4L, `2×10.5 m` 6L) | `Critical` |
| `IRC-GEO-003` | Paved & Earthen Shoulder | `IRC:SP:84-2019`, `IRC:SP:73-2018` | Paved `>= 1.5 m` (`1.5–2.5 m` 2L-PS); Earthen `>= 2.0 m` (open country) | `Major` |
| `IRC-GEO-004` | Median Width (4L/6L) | `IRC:SP:84-2019`, `IRC:SP:87-2019` | Desirable `>= 4.5 m`; Constrained w/ RCC barrier `>= 2.5 m` (must appear in Sch D) | `Critical` (< `2.5 m`); `Major` (< `4.5 m` undeclared) |
| `IRC-GEO-005` | Horizontal Curve Radius | `IRC:SP:84-2019` | Plain/Rolling: Desirable `>= 400 m`, Abs Min `>= 250 m` (Mountainous `150 m` / `75 m`) | `Critical` (< abs min); `Major` (< desirable) |
| `IRC-GEO-006` | Max Superelevation | `IRC:SP:84-2019` | `<= 7.0%` open country; `<= 5.0%` urban/built-up & junctions | `Critical` |
| `IRC-STR-001` | VUP Vertical Clearance | `IRC:SP:84-2019`, `IRC:SP:87-2019` | `vert_clearance_m >= 5.5 m` | `Critical` |
| `IRC-STR-002` | LVUP / SVUP Clearance | `IRC:SP:84-2019`, NHAI Circulars | LVUP `>= 4.0 m` (typical `12.0 m` width); SVUP/CUP `>= 3.0–4.0 m` | `Critical` (< `3.0 m`); `Major` (< `4.0 m` LVUP) |
| `IRC-STR-003` | Bridge Freeboard Over HFL | `IRC:SP:84`, `IRC:6-2017`, `IRC:78` | `soffit_level_m - hfl_m >= required_freeboard(discharge)` (`>= 0.6–1.5 m`) | `Critical` |
| `IRC-PAV-001` | Pavement Design Standards | `IRC:37-2018`, `IRC:58-2015`, `MoRTH 5th Rev` | Verify subgrade CBR input, MSA traffic life (`>= 15/20 yrs`), IITPAVE/rigid slab check present | `Major` |
| `IRC-SAF-001` | Road Safety Audit & Furniture | `IRC:SP:88`, `IRC:35-2015`, `IRC:67-2022` | RSA stage report present; crash barriers on embankments `>= 3.0 m` & bridge approaches | `Major` |

> *Note: Superseded code-edition checks (`IRC:21`, `IRC:18`, `IRC:37-2012`, `IRC:SP:84-2014`, `IRC:67-2012`, `MoRTH 4th Rev`) are handled canonically by **`CMP-COD-01`** in Stage 4A / §6.*

### 4.2 Tier 2 — Local Hybrid RAG (SQLite FTS5 + `instant-distance` RRF)
- **Why Hybrid Search**: Engineering queries rely heavily on exact alphanumeric tokens (`IRC:SP:84-2019`, `MoRTH Clause 401`, `Km 12+450`, `VUP`) that dense vectors blur, alongside semantic paraphrases (*"underpass headroom in urban built-up section"*).
- **Retrieval Pipeline**:
  1. **Lexical Branch**: `SQLite FTS5` (BM25) over `normative_clauses_fts` (`top-25`).
  2. **Dense Vector Branch**: `BAAI/bge-small-en-v1.5` (ONNX INT8, 384-d) queried against pure-Rust `instant-distance` HNSW (`top-25`).
  3. **Reciprocal Rank Fusion (RRF)**: `score(d) = Σ 1 / (60 + rank_i(d))` yields unified `top-20` candidates.
  4. **Optional Cross-Encoder Rerank**: On 8 GB Win7 / RTX 4050 profiles, `ms-marco-MiniLM-L-6-v2` (ONNX INT8, ~20 MB) reranks `top-20 -> top-5` verbatim `NormativeClause` records (keyed by `clause_id`).
- **Normative Copyright & Licensing Strategy**:
  - IRC Codes and MoRTH 5th Revision specifications are copyrighted publications. The open-source/submission distribution **bundles**: (a) structured parametric rule thresholds encoded cleanly in `rules/irc_morth_thresholds.json`, (b) edition-supersession metadata (`IRC:21 -> IRC:112-2020`), and (c) **public-domain NHAI/MoRTH policy circulars** and Hackathon-provided reference clauses.
  - A local `ingest-standards` CLI utility lets NHAI officers import their own organizationally licensed IRC/MoRTH PDFs locally into `normative_clauses` without redistributing copyrighted texts.

### 4.3 Tier 3 — Grounded Local LLM Advisor & Programmatic Citation Verifier Gate
- **Role Boundary**: Invoked *only* on qualitative Schedule D deviation assessments, NHAI policy circular applicability, and generating concise plain-English `suggested_action` explanations—**never** for arithmetic or primary pass/fail classification.
- **Constrained Context**: The local LLM (`Qwen2.5-1.5B/3B/7B` Q4_K_M) receives strictly JSON-formatted deterministic findings, `top-5` retrieved `NormativeClause`s (with immutable `clause_id`, `code_name`, `clause_no`, `full_text`), and DPR `EvidenceRef`s.
- **Programmatic Citation Verifier Gate (Zero Unsupported Assertions)**:
  1. **Schema Validation**: Output must conform to strict JSON schema referencing explicit `clause_id` and `evidence_id` keys (1 bounded grammar-constrained retry on parse failure).
  2. **Existence Check**: Every cited `clause_id` must exist in SQLite `normative_clauses`, and cited `clause_no` must exactly match `normative_clauses.clause_no`.
  3. **Quote Faithfulness Check**: Any quoted standard requirement must achieve `>= 0.85` normalized token overlap against stored `normative_clauses.full_text`.
  4. **Numeric Integrity Check**: Every numerical quantity in LLM output must match `extracted_val` or `expected_val` from the deterministic input payload.
  5. **Fail-Safe Stripping**: Any failure strips the unverified LLM prose, stamps `[CITATION_VERIFICATION_FAILED — Deterministic Rule Output Only]`, and falls back directly to the Tier 1 deterministic finding + verbatim Tier 2 FTS5 normative clauses.

---

## 5. Focus Area (iii): Technical Schedule Validation Matrix (`SCH-X-01`..`SCH-X-08`)

Directly addressing NHAI Deliverable 2 (*"technical schedule validation and cross-document consistency checking"*), `dpr-rules` executes an 8-way relational reconciliation matrix across **Schedules A, B, C, and D**:

| Check ID | Primary Schedule Source | Cross-Checked Against | Deterministic Validation Logic | Default Severity |
|---|---|---|---|---|
| `SCH-X-01` | **Schedule A (Annex-I, III)** | Vol I Salient Features & Vol III Plan & Profile | Project start/end chainage, total length (`<= 50 m` tolerance), and existing carriageway/RoW widths match across documents. | `Critical` |
| `SCH-X-02` | **Schedule A (Annex-I)** | Schedule B Structures | Every existing bridge, culvert, or ROB listed in Schedule A Annex-I maps to an explicit disposition in Schedule B (`Retain` / `Rehabilitate` / `Widen` / `Reconstruct`). | `Major` |
| `SCH-X-03` | **Schedule A (Annex-IV)** | `EsiaClearance` (Vol V ESIA / Clearance Summary) & Plan/Profile | Forest, wildlife, and CRZ chainage intervals shown on alignment drawings match statutory clearance entries in Schedule A Annex-IV. | `Critical` |
| `SCH-X-04` | **Schedule B (Widening / TCS)** | Vol III TCS Schedule & Plan & Profile | Chainage-wise lane configuration (`2L` / `4L` / `6L`), `TCS-1..N` assignment, and bypass/realignment start/end intervals reconcile `100%`. | `Critical` |
| `SCH-X-05` | **Schedule B (Structures)** | Vol II Bridge/Structure Inventory & Vol III GADs | 1-to-1 reconciliation across MJB, MNB, VUP, LVUP, SVUP, ROB, and Culverts: count, chainage (`±50 m`), span arrangement (`N × L`), deck width, and vertical clearance. | `Critical` |
| `SCH-X-06` | **Schedule B (Service Roads & Junctions)** | Vol III Plan & Profile & Vol IV BOQ | Cumulative LHS/RHS service & slip road lengths and major/minor junction counts match BOQ earthwork, pavement, and junction sub-head quantities. | `Major` |
| `SCH-X-07` | **Schedule C (Project Facilities)** | Vol I/II Facility List & Vol IV BOQ | Every toll plaza, truck lay-by, bus bay/shelter, wayside amenity/rest area, ATMS corridor, lighting stretch, and rainwater harvesting unit in Schedule C has priced BOQ line items. | `Major` |
| `SCH-X-08` | **Schedule D (Specs & Deviations)** | Vol II Design Report & Tier 1 Rule Failures | Any geometric or cross-sectional parameter violating `IRC:SP:84/87/73` desirable/ruling norms **must** have an explicit approved deviation entry in Schedule D; undeclared deviations trigger `Critical`. | `Critical` |

---

## 6. Focus Area (iv): Completeness & Consistency Checks (`CMP-*`)

1. **Mandatory DPR Volume & Study Inventory (`CMP-INV-01`)**:
   - Verifies presence and non-empty extracted content of: Executive Summary, Traffic & Axle Load Survey, Topographic Survey, Geotechnical / Subgrade CBR Investigation, Material & Quarry Chart, Pavement Design (`IRC:37` / `IRC:58`), Hydrological & Bridge Design, Road Safety Audit (`IRC:SP:88`), Schedules A–D, Drawings (Plan & Profile, TCS, GADs), BOQ & Abstract of Cost, and LA / Environmental Clearances.
   - Missing statutory schedules/BOQ/GADs -> `Critical`; missing secondary survey appendices -> `Major`.
2. **Chainage Continuity, Gap & Overlap Sweep-Line (`CMP-CHN-01`)**:
   - Executes an `O(N log N)` sweep-line over `chainage_segments` sorted by `start_mm` grouped per `source_role` (`ScheduleB`, `TcsSchedule`, `PlanProfile`) and `HighwaySide`.
   - Detects: **Gaps** (`prev.end_mm < next.start_mm - tolerance_mm`), **Overlaps** (`prev.end_mm > next.start_mm + tolerance_mm`), **Reversed intervals** (`start_mm > end_mm`), **ChainageBasis mixing** (`Design` vs. `Existing` without equation table), and **Total Length Drift** (`sum(distinct_mainline_segments) != Vol1.project_length_mm`).
3. **Multi-Way Structure Count & Span Reconciliation (`CMP-STR-01`)**:
   - Performs 5-way `canonical_key` set diff across `Vol1_SalientFeatures`, `Vol2_BridgeInventory`, `ScheduleB_Structures`, `Vol3_GAD_TitleBlocks`, and `Boq_StructureItems`.
   - Flags: **Orphan GADs** (drawing present, omitted in Schedule B), **Missing GADs** (Schedule B structure lacks drawing), **Span-Total Arithmetic Mismatch** (e.g., `3 × 30 m = 90.0 m` vs stated `total_len_m = 75.0 m`), and **Structure Kind Misclassification** (`total_len_m > 60.0 m` labeled Minor Bridge instead of Major Bridge).
4. **BOQ Arithmetic, Rollup, Unit & Duplicate Consistency (`CMP-BOQ-01`)**:
   - **Line Arithmetic**: `abs(qty * rate_inr - amount_inr) > 1.0 INR` -> `Major` (`Critical` if cumulative discrepancy `> 0.5%` of total cost; `Minor` if rounding `< 0.1%` and `< Rs. 10,000`).
   - **Section & Grand Total Rollup**: `sum(section_items) != section_subtotal` or `sum(sections) != abstract_grand_total`.
   - **Unit-to-MoRTH Validation**: Validates description/MoRTH clause against expected units (`Earthwork`/`Concrete` -> `cum`; `Prime/Tack Coat` -> `sqm`; `Reinforcement Steel` -> `MT`/`kg`; `Crash Barrier` -> `RM`/`m`).
   - **Duplicate Line Detection**: Flags identical `(morth_clause, normalized_description_trigram >= 0.90, unit)` appearing across overlapping BOQ sub-heads.
5. **Outdated Code Edition Detector (`CMP-COD-01`)**:
   - Scans `design_params.code_ref_cited`, Schedule D, and Design Chapters against `normative_clauses.is_superseded`, flagging legacy standards (`IRC:21`, `IRC:18`, `IRC:37-2012`, `IRC:67-2012`, `IRC:SP:84-2014`, `MoRTH 4th Rev`).

---

## 7. Focus Area (v): Structured Observations, HITL Workflow & Exporters

### 7.1 Canonical `ReviewObservation` & `EvidenceRef` Data Contracts

> *Rust struct design specification matching SQLite `observations` and `evidence_links` tables.*

```text
ReviewObservation
├── observation_id: String          // UUID
├── focus_area: FocusArea           // ExtractionGap | TechnicalValidation | ScheduleCrossCheck | CompletenessConsistency
├── severity: Severity              // Critical | Major | Minor | Advisory
├── original_severity: Severity     // Immutable machine-assigned baseline
├── title: String
├── description: String
├── chainage_start_mm: Option<i64>
├── chainage_end_mm: Option<i64>
├── extracted_value: String
├── expected_value_or_rule: String
├── normative_code_clause: Option<String>  // e.g., "IRC:SP:84-2019 Clause 2.10.2"
├── suggested_action: String
├── confidence: f32                 // 1.0 deterministic; calibrated 0..1 OCR/LLM
├── provenance: Provenance          // DeterministicRule | CrossDocumentGraph | RagLlmVerified { citation_verified, cited_clause_ids }
├── evidence: Vec<EvidenceRef>
├── hitl_status: HitlStatus         // Pending | Confirmed | SeverityEdited | Deferred | Dismissed
└── machine_generated: bool         // Enforced true for all automated findings

EvidenceRef
├── evidence_id: String             // UUID
├── doc_id: String
├── doc_name: String
├── doc_role: DprDocumentRole
├── chapter_or_schedule: Option<String>
├── page_number: u32
├── table_or_drawing_ref: Option<String>   // e.g., "Schedule-B Table 2.3" or "GAD-MJB-02"
├── cell_or_line_ref: Option<String>       // e.g., "Row 4, Col 3"
├── bbox_norm: Option<[f32; 4]>            // [x0, y0, x1, y1] normalized 0..1
├── crop_image_path: Option<String>        // Relative path: "crops/<doc_id>_p<page>_<id>.png"
├── verbatim_excerpt: String
└── chainage_mm: Option<i64>
```

### 7.2 Severity Classification Policy (Aligned with Notice p. 2)
- **`Critical` (Affecting Approval)**: Safety/geometric violation below absolute IRC minimum (`VUP < 5.5 m`, curve radius < abs min), missing mandatory Schedule A/B/D scope, Schedule B vs. GAD structure mismatch, missing environmental/forest clearance, cumulative BOQ error `> 0.5%`.
- **`Major`**: Parameter below ruling/desirable IRC norm lacking Schedule D deviation, BOQ line arithmetic/unit mismatch, Schedule C facility omitted from BOQ, superseded IRC/MoRTH code edition, missing mandatory survey/RSA report.
- **`Minor`**: Non-critical chainage formatting inconsistency, missing secondary drawing title-block metadata, minor rounding variance (`< 0.1%` and `< Rs. 10,000`).
- **`Advisory`**: Best-practice guidance, newly issued circular reminder, or low-confidence OCR region (`< 0.55`) flagged with a raw PNG crop for officer visual inspection.

### 7.3 HITL State Machine & Audit Guarantees

```text
                      [Machine Finding Created]
                      (machine_generated = true)
                                  │
                                  ▼
                             ┌─────────┐
             ┌───────────────│ Pending │───────────────┐
             │               └────┬────┘               │
             ▼                    ▼                    ▼
      ┌───────────┐      ┌────────────────┐     ┌───────────┐     ┌───────────┐
      │ Confirmed │      │ SeverityEdited │     │ Deferred  │     │ Dismissed │
      └─────┬─────┘      └───────┬────────┘     └─────┬─────┘     └─────┬─────┘
            │                    │                    │                 │
            └────────────────────┴─────────┬──────────┴─────────────────┘
                                           ▼  (Reopen allowed with rationale)
                                      ┌─────────┐
                                      │ Pending │
                                      └─────────┘
```

- **Audit Guardrails**:
  1. Transitioning to `SeverityEdited`, `Dismissed`, `Deferred`, or reopening to `Pending` **requires** a non-empty `comment` (`>= 10` characters), `reviewer_name`, and `reviewer_role`—enforced in both Rust domain handlers and SQLite `CHECK` constraints.
  2. `original_severity` and `machine_generated = 1` are **immutable**.
  3. Every status transition writes an append-only row to `audit_log` protected by SQLite `BEFORE UPDATE` and `BEFORE DELETE` `RAISE(ABORT)` triggers.

### 7.4 Local Browser HITL Workbench (`axum` / `tiny_http` + `rust-embed`)
- **Zero-Install Web UI**: Serves compiled static HTML5/CSS/JS assets embedded inside the binary via `rust-embed` on `127.0.0.1:<ephemeral_port>` and launches the system browser (Firefox 115 ESR, Chrome 109, Edge 109, or modern Edge/Chrome).
- **Workbench Views**:
  1. **Project Overview & Ingestion Health**: Volume checklist (`CMP-INV-01`), OCR quality heatmap, chainage coverage bar (`0+000` to `End`) highlighting gaps/overlaps.
  2. **Triage Queue**: Filterable by `Severity`, `FocusArea`, `HitlStatus`, `Chainage Range`, and `DocumentRole`, clearly displaying `[Machine-Generated — Officer Review Required]` badges.
  3. **Split-Pane Evidence & Drawing Inspector**: Left pane renders the finding, normative clause text, and `Confidence`; right pane renders an **HTML5 `<canvas>` zoom/pan viewer** over the page/crop PNG with toggleable normalized bounding-box overlays (`Schedule B cell` vs `GAD title block`).
  4. **Officer Action Drawer**: One-click `Confirm` or rationale-gated `Edit Severity` / `Defer` / `Dismiss` + export trigger.

### 7.5 Appraisal Exporters
1. **`review_report.json`**: Complete machine-readable graph snapshot, all `ReviewObservation`s, `EvidenceRef`s, `hitl_reviews`, and `audit_log` checksums.
2. **`review_observations.csv` & `review_observations.xlsx`**: NHAI Appraisal Committee tabular discrepancy tracker (separate tabs for Summary, Critical/Major Findings, Schedule Cross-Check Matrix, BOQ Errors, and HITL Audit Trail).
3. **`appraisal_report.md` & `appraisal_report.html`**: Executive Appraisal Report with embedded base64/relative PNG crop thumbnails of GAD/table evidence, normative citations, and explicit `[AI-Assisted / Officer Review Status]` sign-off columns, ready for browser Print-to-PDF.
