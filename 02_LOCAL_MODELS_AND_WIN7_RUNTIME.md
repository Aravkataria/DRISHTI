# 02 — Local Open-Weights Models, Hardware Budgets & Windows 7 Runtime Architecture

> **Document Scope:** Design specification for the zero-API local model stack, sequential memory scheduler, optional Kaggle fine-tuning strategy, and standalone Windows 7 SP1 x64 low-spec compatibility & portable packaging architecture (Requirements **R3** & **R4**).

---

## 1. Zero-API Local Open-Weights Model Matrix

All inference executes **100% locally inside the standalone Rust binary/package** via ONNX Runtime (`ort`), pure-Rust engines (`instant-distance` / `tract-onnx` / `candle`), and statically linked `llama.cpp` (`llama-cpp-2`). There are **zero external cloud APIs** and **zero external model server daemons** (e.g., no Ollama daemon dependency in the deployed target app).

| Pipeline Role | Selected Open-Weights Model | Params / Config | Format & Quantization | Disk Footprint | Dev RTX 4050 (6141 MiB VRAM, 15.19 GB RAM) | Target Win7 CPU (4 GB / 8 GB RAM, SSE4.2/AVX1) |
|---|---|---|---|---|---|---|
| **Document Layout CV** | `DocLayout-YOLO` (`DocStructBench`) | YOLOv10-based (`imgsz=1024`) | ONNX FP32 (or INT8) | **~75 MB** FP32 (~25 MB INT8) | ~0.5 GB VRAM; ~40–80 ms/page | ~300–450 MB RAM; ~300–800 ms/page |
| **Table Structure CV** | `SLANet` (`PP-StructureV2`) | `<10M` params | ONNX FP32 | **~20–45 MB** | ~0.2 GB VRAM; ~30–80 ms/table | ~200–300 MB RAM; ~766 ms/table |
| **OCR Engine** | `PaddleOCR PP-OCRv4` Mobile (`det` + `cls` + `rec`) | `det` 4.6 + `cls` 0.57 + `rec` 10.4 MB | ONNX FP32 | **~15.6 MB** total *(Server ~195 MB optional on dev)* | ~0.2 GB VRAM; ~80–150 ms/page | ~250–350 MB RAM; ~0.4–1.2 s/page |
| **Dense Embeddings** | `BAAI/bge-small-en-v1.5` | 384 dims, 512 tokens | ONNX **INT8** | **~33 MB** *(133 MB FP32)* | <0.2 GB VRAM; ~3–8 ms/chunk | ~120–180 MB RAM; ~15–40 ms/chunk |
| **Cross-Encoder Reranker** *(Optional)* | `cross-encoder/ms-marco-MiniLM-L-6-v2` | Scalar score, 512 tokens | ONNX **INT8** | **~15–23 MB** *(83 MB FP32)* | <0.2 GB VRAM *(or `bge-reranker-base` ~275 MB)* | ~100–150 MB RAM; ~80–200 ms / 20 chunks *(8 GB profile)* |
| **LLM (Target Win7 4 GB)** | `Qwen2.5-1.5B-Instruct` | 1.5B params, 2K–4K ctx | GGUF **Q4_K_M** | **~0.99 GB** (986 MB) | ~1.5 GB VRAM | **~1.5–1.8 GB RAM**; ~10–18 tok/s (budget Core i3/i5) |
| **LLM (Target Win7 8 GB)** | `Qwen2.5-3B-Instruct` | 3B params, 4K ctx | GGUF **Q4_K_M** | **~1.93 GB** | ~2.5 GB VRAM; ~45–70+ tok/s | **~2.6–3.0 GB RAM**; ~4–7 tok/s (older quad-core i5) |
| **LLM (Dev Workstation)** | `Qwen2.5-7B-Instruct` | 7B params, 4K ctx | GGUF **Q4_K_M** | **~4.68 GB** | **~5.3–5.6 GB VRAM** (`-ngl 99`, or `-ngl 28` if OS holds >0.7 GB VRAM) | N/A *(disabled on 4 GB; too slow on 8 GB CPU)* |
| **Optional VLM (Dev Only)** | `Qwen2.5-VL-3B-Instruct` + `mmproj` | 3B Vision-Language | GGUF **Q4_K_M** | **~1.8–2.0 GB** + **~0.6–1.3 GB** `mmproj` (**~2.4–3.3 GB** total on disk) | **~4.5–5.5 GB VRAM** *(loaded alone when LLM unloaded)* | N/A *(Win7 CPU uses `DocLayout-YOLO` + `PP-OCRv4`)* |

> **Alternative Verified Model Options:** `Table-Transformer` (`TATR`, ~80–170 MB) is retained as an alternative to `SLANet`, and `nomic-embed-text-v1.5` (~135 MB INT8, 768 Matryoshka dims, 8,192 tokens) is available on dev/8 GB profiles if long-context chunking is needed, though `SLANet` + `bge-small-en-v1.5` minimizes Win7 RAM footprint.

---

## 2. Sequential Model Residency & Memory Scheduler

Keeping CV, OCR, embedding, reranker, and LLM models resident simultaneously requires **> 4.5 GB** of active working memory, which will OOM or swap-thrash a 4 GB Windows 7 PC (or exceed the RTX 4050's `6141 MiB` VRAM when running `Qwen2.5-7B` + `Qwen2.5-VL-3B`). The `dpr-cli` orchestrator therefore enforces **strict 3-stage sequential residency** (plus sub-step sequential execution within Stage A and Stage C) with explicit Rust `drop()` and ONNX/GGUF context teardown between models:

```text
┌────────────────────────────────────────────────────────────────────────────┐
│ STAGE A — Vision & Extraction Residency (Sequential Per 20-Page Batch)     │
│   Sub-step A1: pdfium 4-page LRU (~100-150 MB) + DocLayout-YOLO (~300-450 MB) │
│                -> detect page/table/figure boxes -> drop(DocLayout-YOLO)   │
│   Sub-step A2: SLANet (~200-300 MB) on table crops -> drop(SLANet)         │
│   Sub-step A3: PP-OCRv4 Mobile (~250-350 MB) on ROIs -> drop(PP-OCRv4)     │
│   Peak RAM (Win7 CPU): ~500–700 MB (never simultaneous 750–1,100 MB)       │
│   Peak VRAM (Dev GPU): ~1.2 GB                                             │
│   ──► Flush all extracted pages/tables/crops to SQLite ──► UNLOAD STAGE A  │
└────────────────────────────────────┬───────────────────────────────────────┘
                                     ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ STAGE B — Embedding & Hybrid Index Residency                               │
│   Resident: SQLite + instant-distance HNSW + bge-small-en-v1.5 INT8        │
│             (~120-180 MB RAM)                                              │
│   Peak RAM (Win7 CPU): ~350–500 MB | Peak VRAM (Dev GPU): ~0.4 GB          │
│   ──► Persist chunk vectors to disk ──► Explicitly drop(bge-small)         │
└────────────────────────────────────┬───────────────────────────────────────┘
                                     ▼
┌────────────────────────────────────────────────────────────────────────────┐
│ STAGE C — Deterministic Rules -> Stage 4E Retrieval -> Single-LLM Residency│
│   1. Run Tier 1 Deterministic Rules + Schedule A-D Matrix + BOQ Checks     │
│      (0 GB AI overhead; resolves 70–80% of all DPR checks deterministically)│
│   2. Stage 4E Hybrid Retrieval & Rerank (on escalated findings only):      │
│      - SQLite FTS5 + bge-small-en-v1.5 (~120-180 MB) -> RRF top-20         │
│      - (8GB/Dev) ms-marco-MiniLM-L-6-v2 (~100-150 MB) -> top-5 clauses     │
│      - Persist top-5 clauses, then explicitly drop() BOTH bge-small AND    │
│        ms-marco-MiniLM BEFORE loading any LLM (frees ~220-330 MB RAM)      │
│   3. Check `GlobalMemoryStatusEx().ullAvailPhys`:                          │
│      ├─ If Free RAM < 2.5 GB -> AUTO-FALLBACK: Deterministic + FTS5 RAG    │
│      ├─ Win7 4 GB Profile    -> Load Qwen2.5-1.5B Q4_K_M (~1.5-1.8 GB RAM) │
│      ├─ Win7 8 GB Profile    -> Load Qwen2.5-3B Q4_K_M   (~2.6-3.0 GB RAM) │
│      └─ Dev RTX 4050 Profile -> Load Qwen2.5-7B Q4_K_M   (~5.3-5.6 GB VRAM)│
│   Total Process Peak RAM: <= 2.4 GB (4GB Win7) / <= 3.6 GB (8GB Win7)      │
└────────────────────────────────────────────────────────────────────────────┘
```

### Latency & Memory Optimization Rules
1. **Never Call LLM on Clean or Purely Arithmetic Checks**: Deterministic Rust rules (`IRC-GEO-*`, `SCH-X-*`, `CMP-BOQ-01`, `CMP-CHN-01`) handle 70–80% of validations at sub-second speed. Because a 4 GB Core i3/i5 generates ~10–18 tok/s (`1.5B`) or ~4–7 tok/s (`3B`), restricting LLM synthesis strictly to qualitative Schedule D / circular / escalation items keeps total runtime within **20–30 minutes for 1,000 pages** instead of hours.
2. **Digital-First Bypass**: Pages classified by `lopdf` as clean digital text (`>= 40` Unicode chars/page, no scanned image masks) bypass `DocLayout-YOLO` and `PP-OCRv4` entirely unless the page is classified as `DrawingGad` / `DrawingTcs` / `DrawingPlanProfile` or contains complex un-bordered tables.
3. **`DocLayout-YOLO` INT8 Calibration Check**: Default deployment ships `DocLayout-YOLO` FP32 (~75 MB) because it fits comfortably within Stage A's `~500–700 MB` budget; INT8 (~25 MB) is enabled only if golden-dataset benchmarks show `< 1%` title-block F1 drop.

---

## 3. Optional Kaggle Free-Tier Fine-Tuning Strategy (Strictly Non-Blocking)

Per Requirement **R3**, Kaggle's free GPU tier serves strictly as an **additive accuracy booster** in Phase 3—never on the critical path for the Dec 2 MVP Gate.

- **Verified Kaggle Free-Tier Resources**: **2× NVIDIA T4** (`16 GB` VRAM each, `~15 GB` usable per GPU), **30 GPU hours/week**, max **12 hours/session** (idle timeout ~20–60 min).
- **Track 1 — Compact LLM Domain Adaptation (`Unsloth` QLoRA 4-bit)**:
  - Fine-tune `Qwen2.5-1.5B-Instruct` and `Qwen2.5-3B-Instruct` using `Unsloth` (`FastModel` + `load_in_4bit=True`, `device_map="balanced"` across 2× T4) + `SFTTrainer`.
  - **Training Corpus**: Synthetic + anonymized NHAI Schedule A/B/C/D cross-check examples, IRC/MoRTH clause citation pairs, and strict `ReviewObservation` JSON schema compliance (`Critical`/`Major`/`Minor`/`Advisory` + `clause_id` citations).
  - **Direct GGUF Export**: Export directly via `model.save_pretrained_gguf(..., quantization_method="q4_k_m")` for drop-in replacement inside `./models/`.
- **Track 2 — Engineering Drawing & OCR Fine-Tuning**:
  - Fine-tune `DocLayout-YOLO` on annotated Indian NHAI GAD/TCS sheets (Title Block, Span Schedule, Pier/Abutment Elevation, Dimension Legend) and export ONNX with **`opset <= 17`** (mandatory for `onnxruntime.dll 1.14.1` Win7 compatibility).
  - Optionally fine-tune `PP-OCRv4` recognition head on engineering typography (`Ø`, `±`, `°`, `Km`, `Ch.`, `×`) and export via `paddle2onnx` (`opset <= 17`).

---

## 4. Windows 7 SP1 x64 Compatibility & Compiler Toolchain Architecture

### 4.1 Why Stable Rust `1.85+` + `thunk-rs` Beats Pinned `1.75.0` & Nightly Tier-3
- **The Windows 7 Breakage**: Rust `1.78.0` (May 2024) raised the Tier 1 `*-pc-windows-msvc` baseline to Windows 10, causing `std::sync` primitives to emit static imports to `WaitOnAddress` / `WakeByAddressSingle` (`api-ms-win-core-synch-l1-2-0.dll`), which fail at loader startup on Windows 7 SP1.
- **Why Not Pin Rust `1.75.0`?** Although `1.75.0` was the last official Win7 Tier 1 release, modern ecosystem crates (`ort`, `axum`, `tokio`, `pdfium-render`, `candle`) require MSRV up to `1.85` (Edition 2024).
- **Why Not Tier-3 `x86_64-win7-windows-msvc`?** It requires Rust nightly + `-Z build-std` and still fails to patch C/C++ static libraries (`llama.cpp`, `sqlite3`) compiled with modern MSVC that emit `CreateFile2`, `CreateFileMappingFromApp`, or `SetThreadDescription`.
- **Selected Solution — Stable Rust `1.85+` (`x86_64-pc-windows-msvc`) + `thunk-rs`**:
  - Configure `thunk-rs` (`0.3.5`, `features = ["win7"]`) inside `build.rs` (`thunk::thunk()`).
  - **YY-Thunks** intercepts Windows 8/10/11 kernel/sync imports at link time in **both** Rust `std` (`WaitOnAddress`, `WakeByAddressSingle`) and **statically linked** C/C++ libraries (`llama.cpp`, `sqlite3` `CreateFile2`, `SetThreadDescription`), providing verified Win7 user-space fallbacks.
  - **VC-LTL5** redirects MSVC C-Runtime calls to Windows 7's built-in `msvcrt.dll` / system libraries, eliminating any requirement to install the Microsoft Visual C++ Redistributable on locked-down government PCs.
  - Pass `/SUBSYSTEM:CONSOLE,6.01` to the MSVC linker (`6.01` = Windows 7 PE subsystem version).

### 4.2 Conservative CPU ISA Baseline (Preventing `0xC000001D` Crashes)
Low-spec government Win7 machines frequently run **2nd/3rd-generation Intel Core i3/i5** (Sandy Bridge / Ivy Bridge) or older Celeron/Pentium processors that **lack AVX2**. Compiling with `-C target-cpu=native` or `GGML_AVX2=ON` causes immediate `STATUS_ILLEGAL_INSTRUCTION` (`0xC000001D`) crashes.
- **Rust Build Flags**: Explicitly forbid `-C target-cpu=native`; target baseline `x86_64` (`SSE2`/`SSE4.2` runtime-checked only). Ensure pure-Rust vector math (`instant-distance` / `hnsw_rs`) does not force compile-time AVX2 intrinsics.
- **`llama.cpp` ISA Strategy**: Compile `llama.cpp` with `GGML_AVX2=OFF` (targeting `SSE4.2` + `AVX1` baseline) for universal `win7-cpu` portability, or ship dual runtime-dispatched backends (`llama-sse42` / `llama-avx2`) gated by `is_x86_feature_detected!("avx2")`.

### 4.3 Dependency Win7 Compatibility Matrix & Pure-Rust Fallbacks

| Subsystem | Dev Profile (`gpu-dev`) | Win7 CPU Release (`win7-cpu`) | Win7 Compatibility Mechanism | Verified Emergency Fallback |
|---|---|---|---|---|
| **PDF Text & Render** | `lopdf` + `pdfium-render` | `lopdf` + `pdfium-render` (`pdfium.dll`) | Use **`bblanchon/pdfium-binaries`** built **without PartitionAlloc** (upstream Chromium PDFium crashes in `FPDF_InitLibrary` on Win7). | `hayro` (pure-Rust PDF renderer, zero C++ DLLs) |
| **ONNX Runtime** | **`ort = "1.14"` DirectML EP** (not CUDA EP, since ORT 1.14.1 CUDA EP targets CUDA 11.8/cuDNN 8) | **`ort = "1.14"` + `onnxruntime.dll` 1.14.1** (CPU EP) | Pinning `ort = "1.14"` across both profiles keeps one shared Rust API. ORT `1.14.1` is the **final official Win7 release** (`1.15.0+` dropped Win7); `YY-Thunks` cannot patch prebuilt third-party DLLs. | `tract-onnx` (`pure-onnx-ocr`) for `PP-OCRv4` & `bge-small` (zero C++ DLLs) |
| **Local LLM** | `llama-cpp-2` (`--features cuda`, **CUDA 12.x Toolkit** reserved strictly for `llama-cpp-2`) | `llama-cpp-2` static `llama.cpp` (`GGML_AVX2=OFF`) | Static C++ archive thunked via **`thunk-rs` (`YY-Thunks` `win7`)**; source-patch `CreateFile2` -> `CreateFileW` if any un-thunked Win8 symbol surfaces in `dumpbin`. | `candle` GGUF (`Qwen2` CPU pure Rust, zero C++ FFI) |
| **DB & Hybrid Search** | `rusqlite` (`bundled` + `fts5`) + `instant-distance` | Same | Pure C `sqlite3.c` compiled with `_WIN32_WINNT=0x0601` + pure Rust HNSW (`instant-distance`). | `sqlite-vec` (single-file C extension under 50k chunks) |
| **Excel / CSV** | `calamine` + `rust_xlsxwriter` + `csv` | Same | Pure Rust (zero Win32/COM Excel installation dependency). | N/A |

---

## 5. HITL UI Choice for Windows 7 SP1

Native Rust GUI frameworks face severe compatibility hazards on offline Win7 government desktops:
- **WebView2**: Final Win7 version (`v109`, SDK `<= 1.0.1518.x`) is rarely pre-installed offline without admin rights, and bundling Fixed Version adds `> 150 MB` of unpatched Chromium binaries.
- **`eframe` / `egui`**: `egui_wgpu` requires D3D11.1/Vulkan; `egui_glow` requires OpenGL 2.0+, whereas Win7 fallback/RDP display drivers expose only **OpenGL 1.1**, causing immediate GPU initialization crashes.

**Selected UI Architecture — Embedded `axum` (with `tiny_http` sync fallback) + `rust-embed` Localhost Browser UI**:
1. Adds only `~3–5 MB` to the binary with **zero GPU/OpenGL/D3D driver risk**.
2. Opens automatically in **Mozilla Firefox 115 ESR** (supported on Win7 through **March 2027**), Chrome 109, or Edge 109—delivering hardware-independent HTML5 `<canvas>` zoom/pan over multi-megapixel GAD drawings with toggleable normalized bounding-box evidence overlays.
3. **`tiny_http` Fallback**: If `tokio`/`mio` IOCP raises edge-case issues on an unpatched Win7 build, compile/switch to pure synchronous `tiny_http`.
4. **Offline IE11-Only / AppLocker Fallback**: Ship an optional portable `Firefox 115 ESR` folder on distribution media, or activate a minimal **`slint` (`SoftwareRenderer`)** pure-CPU native queue viewer if browser execution is locked down.

---

## 6. Portable Single-Folder `.zip` Packaging Layout

Designed for **zero installer, zero admin privileges, zero registry writes, and zero VC++ Redistributable**:

```text
nhai-dpr-reviewer-win7-x64/
├── nhai-dpr-reviewer.exe             # Single static-thunked Rust CLI + HITL web server
├── onnxruntime.dll                   # Official ONNX Runtime v1.14.1 (Win7-compatible CPU)
├── pdfium.dll                        # bblanchon/pdfium-binaries (PartitionAlloc disabled)
├── launch_review.bat                 # Convenience launcher (opens browser & runs portable profile)
├── rules/                            # Declarative IRC/MoRTH threshold JSONs & public circulars
│   ├── irc_morth_thresholds.json
│   └── code_editions.json
├── models/                           # Local open-weights ONNX & GGUF models
│   ├── doclayout_yolo_docstructbench_imgsz1024.onnx
│   ├── slanet_table_structure.onnx
│   ├── ppocrv4_mobile_{det,cls,rec}.onnx
│   ├── bge_small_en_v1.5_int8.onnx
│   ├── ms_marco_minilm_l6_v2_int8.onnx   # Optional (8GB profile)
│   └── qwen2.5-1.5b-instruct-q4_k_m.gguf # (or 3B on 8GB / 7B on GPU Dev)
└── data/                             # All relative runtime state written locally here
    ├── dpr_kg.sqlite                 # DprKnowledgeGraph + FTS5 + HITL + audit_log
    ├── crops/                        # Cropped PNG evidence snippets for drawings & tables
    └── exports/                      # Generated JSON, CSV, XLSX, MD, HTML Appraisal Reports
```
