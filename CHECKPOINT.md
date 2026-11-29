# NHAI Hackathon 8.0 — Final Verified Checkpoint (2026-11-29)

## 1. Completed Build & Verification
- **Workspace unit tests (`cargo test --workspace`):** **14/14 passed** (`0 failed`).
  - `dpr-core`: 3/3 passed
  - `dpr-hitl`: 1/1 passed
  - `dpr-ingest`: 1/1 passed
  - `dpr-kg`: 2/2 passed
  - `dpr-rag-llm`: 2/2 passed (incl. `bge_onnx_loads_and_embeds_if_present`: `sim_rel=0.8281 > sim_unrel=0.5376`)
  - `dpr-rules`: 2/2 passed
  - `dpr-vision`: 3/3 passed (`parses_gad_title_block_text`, `ppocr_det_loads_and_runs_if_present`, `ppocr_cls_and_rec_load_and_run_if_present`)
- **Windows 7 Release Binary (`cargo build --release -p dpr-cli --features win7`):**
  - Built in `4m 20s` (`VC-LTL5` + `YY-Thunks`), copied to `dist\nhai-dpr-reviewer-win7-x64\nhai-dpr-reviewer.exe` (`42.91 MB`).
  - `dumpbin /headers`: `6.01 operating system version`, `6.01 subsystem version`.
  - `dumpbin /imports`: `kernel32.dll`, `ntdll.dll`, `KERNEL32.dll`, `WS2_32.dll`, `msvcrt.dll` only.
  - Base GGUF backup moved out of `dist\` to `kaggle\backup\qwen2.5-1.5b-instruct-q4_k_m.base.gguf.bak`.

## 2. Kaggle Fine-Tuning & Held-Out `NH-753B` Test Results
- **Zero-leakage synthetic dataset:** `kaggle\train_synthetic.jsonl` (350 rows) and `kaggle\val_synthetic.jsonl` (70 rows).
- **Kaggle QLoRA (`trainer_state.json`):** `train_loss=0.0341` vs `eval_loss=0.0332` at step 120; best `eval_loss=0.03317` at step 126 (epoch 3.0) — clean convergence with no overfitting/underfitting.
- **Full 15-File `NH-753B` Held-Out Audit (`--enable-llm --llm-max-findings 3`):**
  - `Discovered=15, Ingested=15, Pages=650, OCRNeeded=9, Segments=266, Structures=122, BOQ=201, ExcelErrors=1373, DesignParams=523`
  - `[Vision] PP-OCRv4 ONNX analyzed 6 rendered drawing/scanned page(s), avg_text_density=0.0156`
  - `[LLM] Citation Verifier Gate: verified=3, rejected_fallback=0`
  - `[Audit] NormativeClauses=10, Observations=65 (Critical=4, Major=60, Minor=1, Advisory=0) in 90.94s`
