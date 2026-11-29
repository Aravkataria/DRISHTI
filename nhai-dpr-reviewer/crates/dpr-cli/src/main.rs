use anyhow::Result;
use clap::{Parser, Subcommand};
use dpr_hitl::{
    bind_live_server, export_all_reports, render_html_workbench, serve_bound_workbench,
    LiveWorkbenchState,
};
use dpr_ingest::{ingest_directory_with_progress, IngestOptions};
use dpr_kg::DprKnowledgeGraph;
use dpr_rag_llm::{
    enrich_observations_with_local_llm, hybrid_retrieve_clauses, seed_default_normative_corpus,
    LocalModelStatus,
};
use dpr_rules::{run_all_deterministic_checks, summarize_observations};
use dpr_vision::{PpOcrOnnxDetector, VisionModelPaths};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(
    name = "nhai-dpr-reviewer",
    about = "NHAI Hackathon 8.0 — Offline Rust DPR Review & Validation Engine"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Ingest a DPR project directory, populate DprKnowledgeGraph, run checks, and export reports.
    Audit {
        /// Path to DPR project directory
        #[arg(long)]
        input: PathBuf,
        /// Output directory for SQLite DB and appraisal reports
        #[arg(long, default_value = "data")]
        out: PathBuf,
        /// Project title for appraisal reports
        #[arg(long, default_value = "National Highway DPR")]
        title: String,
        /// Models directory (local ONNX / GGUF weights)
        #[arg(long, default_value = "models")]
        models: PathBuf,
        /// Skip PDFs larger than this size in MB (for ultra-low-spec RAM limits)
        #[arg(long, default_value_t = 500)]
        max_pdf_mb: u64,
        /// Optional bind address (e.g. 127.0.0.1:8080) to start the interactive HITL workbench
        #[arg(long)]
        serve: Option<String>,
        /// Enable in-process local Qwen2.5 GGUF advisor + Citation Verifier on top escalated findings
        #[arg(long, default_value_t = false)]
        enable_llm: bool,
        /// Maximum number of escalated observations to enrich with the local LLM
        #[arg(long, default_value_t = 3)]
        llm_max_findings: usize,
    },
    /// Query the local normative IRC/MoRTH hybrid RAG index.
    SearchClause {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        query: String,
        #[arg(long, default_value_t = 5)]
        top_k: usize,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Audit {
            input,
            out,
            title,
            models,
            max_pdf_mb,
            serve,
            enable_llm,
            llm_max_findings,
        } => {
            let t0 = Instant::now();
            std::fs::create_dir_all(&out)?;
            let db_path = out.join("dpr_kg.sqlite");
            if db_path.exists() {
                std::fs::remove_file(&db_path)?;
            }
            let kg = Arc::new(Mutex::new(DprKnowledgeGraph::open_file(&db_path)?));
            let seeded = {
                let guard = kg.lock().map_err(|_| anyhow::anyhow!("kg lock poisoned"))?;
                seed_default_normative_corpus(&guard)?
            };

            let live_state = Arc::new(Mutex::new(LiveWorkbenchState::default()));
            let push_progress = |pct: u8, stage: &str, msg: &str| {
                if let Ok(mut st) = live_state.lock() {
                    st.push(pct, stage, msg);
                }
            };

            let server_handle = if let Some(ref addr) = serve {
                let server = bind_live_server(addr)?;
                let title_cl = title.clone();
                let kg_cl = Arc::clone(&kg);
                let st_cl = Arc::clone(&live_state);
                let crops_serve = out.join("crops");
                let handle = std::thread::spawn(move || {
                    let _ = serve_bound_workbench(
                        server,
                        &title_cl,
                        kg_cl,
                        st_cl,
                        Some(crops_serve.as_path()),
                    );
                });
                #[cfg(windows)]
                {
                    let url = format!("http://{addr}");
                    let _ = std::process::Command::new("cmd")
                        .args(["/C", "start", "", &url])
                        .spawn();
                }
                Some(handle)
            } else {
                None
            };

            push_progress(5, "Models", "Probing local ONNX & GGUF model weights...");
            let vision_paths = VisionModelPaths::from_models_dir(&models);
            let rag_status = LocalModelStatus::probe(&models);
            println!(
                "[Models] Vision available: {:?} | BGE-INT8: {} | Reranker: {} | LLM GGUF: {:?}",
                vision_paths.available_models(),
                rag_status.bge_embed_onnx_present,
                rag_status.reranker_onnx_present,
                rag_status.qwen_gguf_present
            );

            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()));
            let pdfium_dll_path = exe_dir
                .map(|d| d.join("pdfium.dll"))
                .filter(|p| p.exists())
                .or_else(|| {
                    let local = PathBuf::from("pdfium.dll");
                    if local.exists() { Some(local) } else { None }
                });
            let crops_dir = out.join("crops");
            println!(
                "[Runtime] PDFium DLL: {:?}",
                pdfium_dll_path.as_ref().map(|p| p.display().to_string())
            );

            push_progress(15, "Ingestion", &format!("Ingesting DPR files from {}...", input.display()));
            let ingest_summary = {
                let guard = kg.lock().map_err(|_| anyhow::anyhow!("kg lock poisoned"))?;
                ingest_directory_with_progress(
                    &input,
                    &guard,
                    &IngestOptions {
                        max_pdf_size_mb: max_pdf_mb,
                        max_pages_per_pdf: None,
                        pdfium_dll_path,
                        crops_dir: Some(crops_dir.clone()),
                    },
                    |done, total, fname| {
                        let pct = 15 + ((done.saturating_sub(1) * 40) / total.max(1)) as u8;
                        push_progress(pct, "Ingestion", &format!("[{done}/{total}] {fname}"));
                    },
                )?
            };
            push_progress(
                55,
                "Ingestion",
                &format!(
                    "Ingested {}/{} files ({} pages, {} segments, {} structures, {} BOQ items)",
                    ingest_summary.files_ingested,
                    ingest_summary.files_discovered,
                    ingest_summary.pages_extracted,
                    ingest_summary.chainage_segments_extracted,
                    ingest_summary.structures_extracted,
                    ingest_summary.boq_items_extracted,
                ),
            );
            println!(
                "[Ingest] Discovered={}, Ingested={}, Pages={}, OCRNeeded={}, Segments={}, Structures={}, BOQ={}, ExcelErrors={}, DesignParams={}",
                ingest_summary.files_discovered,
                ingest_summary.files_ingested,
                ingest_summary.pages_extracted,
                ingest_summary.pages_needing_ocr,
                ingest_summary.chainage_segments_extracted,
                ingest_summary.structures_extracted,
                ingest_summary.boq_items_extracted,
                ingest_summary.excel_formula_errors,
                ingest_summary.design_params_extracted,
            );
            if !ingest_summary.skipped_files.is_empty() {
                println!("[Ingest Skipped] {:?}", ingest_summary.skipped_files);
            }

            if vision_paths.ppocr_det_onnx.exists() && crops_dir.exists() {
                let pngs: Vec<PathBuf> = std::fs::read_dir(&crops_dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
                    .collect();
                if !pngs.is_empty() {
                    match PpOcrOnnxDetector::load(&vision_paths.ppocr_det_onnx) {
                        Ok(det) => {
                            let mut densities = Vec::new();
                            for p in pngs.iter().take(6) {
                                if let Ok(d) = det.detect_text_density_from_image_path(p) {
                                    densities.push(d);
                                }
                            }
                            if !densities.is_empty() {
                                let avg = densities.iter().sum::<f32>() / densities.len() as f32;
                                let msg = format!(
                                    "PP-OCRv4 ONNX analyzed {} rendered drawing/scanned page(s), avg_text_density={:.4}",
                                    densities.len(),
                                    avg
                                );
                                push_progress(65, "Vision OCR", &msg);
                                println!("[Vision] {msg}");
                            }
                        }
                        Err(e) => println!("[Vision] PP-OCRv4 ONNX load skipped: {e}"),
                    }
                }
            }

            push_progress(72, "Rules Engine", "Running deterministic IRC/MoRTH & Schedule A-D checks...");
            let mut obs = {
                let guard = kg.lock().map_err(|_| anyhow::anyhow!("kg lock poisoned"))?;
                run_all_deterministic_checks(&guard)?
            };
            push_progress(78, "Rules Engine", &format!("Generated {} deterministic observations", obs.len()));
            if enable_llm {
                push_progress(82, "Local AI", &format!("Running Qwen2.5-1.5B GGUF + Citation Verifier (max_findings={llm_max_findings})..."));
                println!("[LLM] Running sequential Qwen2.5 GGUF advisor (max_findings={llm_max_findings})...");
                let llm_res = {
                    let guard = kg.lock().map_err(|_| anyhow::anyhow!("kg lock poisoned"))?;
                    enrich_observations_with_local_llm(&guard, &models, &mut obs, llm_max_findings)
                };
                match llm_res {
                    Ok((v, r)) => {
                        push_progress(92, "Local AI", &format!("Citation Verifier Gate: verified={v}, rejected_fallback={r}"));
                        println!("[LLM] Citation Verifier Gate: verified={v}, rejected_fallback={r}");
                    }
                    Err(e) => println!("[LLM] Skipped due to runtime error (deterministic output intact): {e}"),
                }
            }
            push_progress(96, "Export", "Writing JSON, CSV, Markdown, and HTML appraisal reports...");
            let val_sum = summarize_observations(&obs);
            let export_sum = export_all_reports(&out, &title, &obs)?;

            println!(
                "[Audit] NormativeClauses={}, Observations={} (Critical={}, Major={}, Minor={}, Advisory={}) in {:.2}s",
                seeded,
                val_sum.total_observations,
                val_sum.critical,
                val_sum.major,
                val_sum.minor,
                val_sum.advisory,
                t0.elapsed().as_secs_f64()
            );
            println!(
                "[Exports] Written to {} (review_report.json, review_observations.csv, appraisal_report.md, appraisal_report.html)",
                out.display()
            );

            if let Some(handle) = server_handle {
                let html = render_html_workbench(&export_sum, &obs);
                let obs_json = serde_json::to_string_pretty(&obs)?;
                if let Ok(mut st) = live_state.lock() {
                    st.html = Some(html);
                    st.observations_json = Some(obs_json);
                    st.push(100, "Complete", &format!("Audit finished in {:.2}s ({} observations)", t0.elapsed().as_secs_f64(), val_sum.total_observations));
                    st.done = true;
                }
                let _ = handle.join();
            }
        }
        Commands::SearchClause { db, query, top_k } => {
            let kg = DprKnowledgeGraph::open_file(&db)?;
            let hits = hybrid_retrieve_clauses(&kg, &query, top_k)?;
            for h in hits {
                println!("[{}] {} Cl. {}: {} — {}", h.clause_id, h.code_name, h.clause_no, h.title, h.full_text);
            }
        }
    }
    Ok(())
}
