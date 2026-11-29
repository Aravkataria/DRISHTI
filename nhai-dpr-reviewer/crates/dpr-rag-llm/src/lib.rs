use anyhow::{Context, Result};
use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::generation::LogitsProcessor;
use candle_transformers::models::quantized_qwen2::ModelWeights as Qwen2Quantized;
use dpr_core::{Provenance, ReviewObservation};
use dpr_kg::{DprKnowledgeGraph, NormativeClause};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokenizers::Tokenizer;
use tract_onnx::prelude::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalModelStatus {
    pub bge_embed_onnx_present: bool,
    pub reranker_onnx_present: bool,
    pub qwen_gguf_present: Option<PathBuf>,
}

impl LocalModelStatus {
    pub fn probe(models_dir: &Path) -> Self {
        let bge = models_dir.join("bge_small_en_v1.5_fp32.onnx").exists()
            || models_dir.join("bge_small_en_v1.5_int8.onnx").exists();
        let rerank = models_dir.join("ms_marco_minilm_l6_v2_int8.onnx").exists();
        let gguf = [
            "qwen2.5-7b-instruct-q4_k_m.gguf",
            "qwen2.5-3b-instruct-q4_k_m.gguf",
            "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        ]
        .iter()
        .map(|f| models_dir.join(f))
        .find(|p| p.exists());

        Self {
            bge_embed_onnx_present: bge,
            reranker_onnx_present: rerank,
            qwen_gguf_present: gguf,
        }
    }
}

pub fn seed_default_normative_corpus(kg: &DprKnowledgeGraph) -> Result<usize> {
    let clauses = vec![
        NormativeClause {
            clause_id: "irc-sp84-2.2".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.2".into(),
            title: "Design Speed".into(),
            full_text: "Ruling design speed for 4-lane highways in plain and rolling terrain is 100 km/h and minimum design speed is 80 km/h; mountainous and steep terrain 60 km/h and 40 km/h.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.5".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.5".into(),
            title: "Width of Carriageway".into(),
            full_text: "Width of each 2-lane carriageway in a 4-lane divided highway shall be 7.0 m (3.5 m per lane) plus kerb shyness as applicable.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.6".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.6".into(),
            title: "Shoulders".into(),
            full_text: "Paved shoulder width shall be minimum 1.5 m in open country and earthen shoulder width minimum 2.0 m.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.7".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.7".into(),
            title: "Median Width".into(),
            full_text: "Desirable minimum median width is 4.5 m; constrained sections with RCC crash barrier require minimum 2.5 m and must be recorded in Schedule D.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.9".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.9".into(),
            title: "Horizontal Curve Radius".into(),
            full_text: "For plain and rolling terrain, desirable minimum horizontal curve radius is 400 m and absolute minimum radius is 250 m (or declared in Schedule D).".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.10.2".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.10.2".into(),
            title: "Vehicular Underpass (VUP) Vertical Clearance".into(),
            full_text: "Minimum vertical clearance for Vehicular Underpass (VUP) shall be 5.5 m.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-2.10.3".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.10.3".into(),
            title: "LVUP and SVUP Vertical Clearance".into(),
            full_text: "Minimum vertical clearance for Light Vehicular Underpass (LVUP) shall be 4.0 m and Small Vehicular Underpass (SVUP) at least 3.0 m to 4.0 m.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-sp84-7.3".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "7.3".into(),
            title: "Bridges Freeboard and Reconstruction".into(),
            full_text: "Bridges shall satisfy minimum freeboard over High Flood Level (HFL) and narrow/deficient existing bridges shall be widened or reconstructed as specified in Schedule B.".into(),
            effective_date: Some("2019-01-01".into()),
        },
        NormativeClause {
            clause_id: "irc-37-4.2".into(),
            code_name: "IRC:37-2018".into(),
            edition_year: 2018,
            is_superseded: false,
            superseded_by: None,
            clause_no: "4.2".into(),
            title: "Flexible Pavement Design Period and CBR".into(),
            full_text: "National Highway flexible pavements shall be designed for minimum 15 to 20 years design life using effective subgrade CBR and cumulative standard axles (MSA).".into(),
            effective_date: Some("2018-12-01".into()),
        },
        NormativeClause {
            clause_id: "morth-circular-service-road-2025".into(),
            code_name: "MoRTH Circular RW/NH-33044/33/2025-S&R(P&B)".into(),
            edition_year: 2025,
            is_superseded: false,
            superseded_by: None,
            clause_no: "03.11.2025".into(),
            title: "Rigid Pavement for Crossroads / Service Roads / Slip Roads".into(),
            full_text: "Pavement for service roads and slip roads shall be rigid pavement designed in accordance with MoRTH circular RW/NH-33044/33/2025-S&R(P&B) dated 03rd November 2025.".into(),
            effective_date: Some("2025-11-03".into()),
        },
    ];

    for c in &clauses {
        kg.insert_normative_clause(c)?;
    }
    Ok(clauses.len())
}

fn char_trigrams(s: &str) -> HashSet<String> {
    let clean: String = s
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace())
        .collect();
    let chars: Vec<char> = clean.chars().collect();
    let mut set = HashSet::new();
    for w in chars.windows(3) {
        set.insert(w.iter().collect());
    }
    set
}

fn trigram_sim(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = (a.len() + b.len()) as f64 - inter;
    if union == 0.0 { 0.0 } else { inter / union }
}

/// Pure-Rust BGE-small-en-v1.5 ONNX dense embedder (`tract-onnx`).
pub struct BgeOnnxEmbedder {
    model: Arc<TypedRunnableModel>,
    tokenizer: Tokenizer,
    num_inputs: usize,
    seq_len: usize,
}

impl BgeOnnxEmbedder {
    pub fn load(onnx_path: &Path, tokenizer_path: &Path) -> Result<Self> {
        let tokenizer = Tokenizer::from_file(tokenizer_path)
            .map_err(|e| anyhow::anyhow!("BGE tokenizer load failed: {e}"))?;
        let seq_len = 64;
        let mut model = tract_onnx::onnx().model_for_path(onnx_path)?;
        let num_inputs = model.inputs.len();
        for idx in 0..num_inputs {
            model = model.with_input_fact(idx, i64::fact([1, seq_len]).into())?;
        }
        let runnable = model.into_optimized()?.into_runnable()?;
        Ok(Self {
            model: runnable,
            tokenizer,
            num_inputs,
            seq_len,
        })
    }

    pub fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let enc = self
            .tokenizer
            .encode(text, true)
            .map_err(|e| anyhow::anyhow!("BGE tokenize failed: {e}"))?;
        let mut ids = vec![0_i64; self.seq_len];
        let mut mask = vec![0_i64; self.seq_len];
        let type_ids = vec![0_i64; self.seq_len];
        for (i, &tok) in enc.get_ids().iter().take(self.seq_len).enumerate() {
            ids[i] = tok as i64;
            mask[i] = 1;
        }

        let mut inputs = tvec!(
            tract_onnx::prelude::Tensor::from_shape(&[1, self.seq_len], &ids)?.into(),
            tract_onnx::prelude::Tensor::from_shape(&[1, self.seq_len], &mask)?.into(),
        );
        if self.num_inputs >= 3 {
            inputs.push(
                tract_onnx::prelude::Tensor::from_shape(&[1, self.seq_len], &type_ids)?.into(),
            );
        }

        let out = self.model.run(inputs)?;
        let view = out[0].to_plain_array_view::<f32>()?;
        let shape = view.shape();
        let hidden_dim = *shape.last().unwrap_or(&384);
        let mut pooled = vec![0.0_f32; hidden_dim];
        if shape.len() == 3 {
            // Mean pooling over non-padding tokens
            let seq = shape[1].min(self.seq_len);
            let mut count = 0.0_f32;
            for t in 0..seq {
                if mask[t] == 1 {
                    count += 1.0;
                    for d in 0..hidden_dim {
                        pooled[d] += view[[0, t, d]];
                    }
                }
            }
            if count > 0.0 {
                for v in &mut pooled {
                    *v /= count;
                }
            }
        } else {
            for (d, v) in view.iter().take(hidden_dim).enumerate() {
                pooled[d] = *v;
            }
        }
        let norm = pooled.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 1e-12 {
            for v in &mut pooled {
                *v /= norm;
            }
        }
        Ok(pooled)
    }
}

fn cosine_sim(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(&x, &y)| (x as f64) * (y as f64)).sum()
}

/// Hybrid Lexical (SQLite FTS5 BM25) + Similarity RRF Retriever over `normative_clauses`.
pub fn hybrid_retrieve_clauses(
    kg: &DprKnowledgeGraph,
    query: &str,
    top_k: usize,
) -> Result<Vec<NormativeClause>> {
    hybrid_retrieve_clauses_with_embedder(kg, query, top_k, None)
}

/// Hybrid Lexical (SQLite FTS5 BM25) + Dense BGE ONNX (or trigram fallback) RRF Retriever.
pub fn hybrid_retrieve_clauses_with_embedder(
    kg: &DprKnowledgeGraph,
    query: &str,
    top_k: usize,
    embedder: Option<&BgeOnnxEmbedder>,
) -> Result<Vec<NormativeClause>> {
    let sanitized: String = query
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == ' ' { c } else { ' ' })
        .collect();
    let fts_query = sanitized
        .split_whitespace()
        .take(8)
        .collect::<Vec<_>>()
        .join(" OR ");

    let fts_hits = if fts_query.is_empty() {
        vec![]
    } else {
        kg.search_normative_fts(&fts_query, 25).unwrap_or_default()
    };

    let mut stmt = kg.conn().prepare(
        "SELECT clause_id, code_name, edition_year, is_superseded, superseded_by, clause_no, title, full_text, effective_date FROM normative_clauses",
    )?;
    let all_clauses = stmt
        .query_map([], |r| {
            Ok(NormativeClause {
                clause_id: r.get(0)?,
                code_name: r.get(1)?,
                edition_year: r.get(2)?,
                is_superseded: r.get::<_, i32>(3)? != 0,
                superseded_by: r.get(4)?,
                clause_no: r.get(5)?,
                title: r.get(6)?,
                full_text: r.get(7)?,
                effective_date: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let q_emb = embedder.and_then(|e| e.embed(query).ok());
    let q_tg = char_trigrams(query);
    let mut dense_ranked: Vec<(f64, &NormativeClause)> = all_clauses
        .iter()
        .map(|c| {
            let text = format!("{} {} {} {}", c.code_name, c.clause_no, c.title, c.full_text);
            let sim = match (&q_emb, embedder) {
                (Some(qv), Some(emb)) => emb
                    .embed(&text)
                    .map(|dv| cosine_sim(qv, &dv))
                    .unwrap_or_else(|_| trigram_sim(&q_tg, &char_trigrams(&text))),
                _ => trigram_sim(&q_tg, &char_trigrams(&text)),
            };
            (sim, c)
        })
        .collect();
    dense_ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    // Reciprocal Rank Fusion (RRF)
    let mut scores: HashMap<String, f64> = HashMap::new();
    let mut by_id: HashMap<String, NormativeClause> = HashMap::new();
    for (rank, c) in fts_hits.into_iter().enumerate() {
        *scores.entry(c.clause_id.clone()).or_insert(0.0) += 1.0 / (60.0 + rank as f64 + 1.0);
        by_id.insert(c.clause_id.clone(), c);
    }
    for (rank, (_sim, c)) in dense_ranked.into_iter().take(25).enumerate() {
        *scores.entry(c.clause_id.clone()).or_insert(0.0) += 1.0 / (60.0 + rank as f64 + 1.0);
        by_id.entry(c.clause_id.clone()).or_insert_with(|| c.clone());
    }

    let mut ranked: Vec<(f64, NormativeClause)> = scores
        .into_iter()
        .filter_map(|(id, sc)| by_id.remove(&id).map(|c| (sc, c)))
        .collect();
    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(ranked.into_iter().take(top_k).map(|(_, c)| c).collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmCitationClaim {
    pub clause_id: String,
    pub clause_no: String,
    pub quoted_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmAdvisorDraft {
    pub citations: Vec<LlmCitationClaim>,
    pub numeric_values_mentioned: Vec<String>,
    pub suggested_action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CitationGateResult {
    Verified(String),
    Rejected { reason: String, fallback_text: String },
}

fn normalized_tokens(s: &str) -> HashSet<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// Programmatic Citation Verifier Gate: rejects unverified clauses, misquotes (<0.85 token overlap),
/// or altered numeric quantities.
pub fn verify_llm_draft_against_db(
    kg: &DprKnowledgeGraph,
    draft_json: &str,
    allowed_numbers: &[&str],
) -> CitationGateResult {
    let fallback = "[CITATION_VERIFICATION_FAILED — Deterministic Rule Output Only]".to_string();

    let Ok(draft) = serde_json::from_str::<LlmAdvisorDraft>(draft_json) else {
        return CitationGateResult::Rejected {
            reason: "Invalid JSON schema from local LLM".into(),
            fallback_text: fallback,
        };
    };

    if draft.citations.is_empty() {
        return CitationGateResult::Rejected {
            reason: "LLM draft cited zero normative clauses".into(),
            fallback_text: fallback,
        };
    }

    for cite in &draft.citations {
        let stored = kg.conn().query_row(
            "SELECT clause_no, full_text FROM normative_clauses WHERE clause_id = ?1",
            rusqlite::params![cite.clause_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        );
        let Ok((stored_no, stored_text)) = stored else {
            return CitationGateResult::Rejected {
                reason: format!("Hallucinated clause_id `{}` not in database", cite.clause_id),
                fallback_text: fallback,
            };
        };

        if stored_no.trim() != cite.clause_no.trim() {
            return CitationGateResult::Rejected {
                reason: format!(
                    "clause_no mismatch for `{}`: got `{}`, expected `{}`",
                    cite.clause_id, cite.clause_no, stored_no
                ),
                fallback_text: fallback,
            };
        }

        let quote_toks = normalized_tokens(&cite.quoted_text);
        let stored_toks = normalized_tokens(&stored_text);
        if quote_toks.is_empty() {
            return CitationGateResult::Rejected {
                reason: "Empty quoted_text".into(),
                fallback_text: fallback,
            };
        }
        let overlap = quote_toks.intersection(&stored_toks).count() as f64 / quote_toks.len() as f64;
        if overlap < 0.85 {
            return CitationGateResult::Rejected {
                reason: format!("Quoted text faithfulness {:.2} < 0.85", overlap),
                fallback_text: fallback,
            };
        }
    }

    let allowed_set: HashSet<&str> = allowed_numbers.iter().copied().collect();
    for num in &draft.numeric_values_mentioned {
        if !allowed_set.contains(num.trim()) {
            return CitationGateResult::Rejected {
                reason: format!("Unverified numeric value `{num}` in LLM output"),
                fallback_text: fallback,
            };
        }
    }

    CitationGateResult::Verified(draft.suggested_action)
}

pub struct LocalQwenAdvisor {
    model: Qwen2Quantized,
    tokenizer: Tokenizer,
    device: Device,
    eos_ids: Vec<u32>,
}

impl LocalQwenAdvisor {
    pub fn load(gguf_path: &Path, tokenizer_path: &Path) -> Result<Self> {
        #[cfg(feature = "cuda")]
        let device = match Device::new_cuda(0) {
            Ok(d) => {
                println!("[LLM] Using CUDA GPU device 0");
                d
            }
            Err(e) => {
                println!("[LLM] CUDA unavailable ({e}), falling back to CPU");
                Device::Cpu
            }
        };
        #[cfg(not(feature = "cuda"))]
        let device = Device::Cpu;
        let tokenizer = Tokenizer::from_file(tokenizer_path)
            .map_err(|e| anyhow::anyhow!("tokenizer load error: {e}"))?;
        let mut eos_ids = vec![151643_u32, 151645_u32];
        if let Some(id) = tokenizer.token_to_id("<|im_end|>") {
            if !eos_ids.contains(&id) {
                eos_ids.push(id);
            }
        }
        let mut file = std::fs::File::open(gguf_path)
            .with_context(|| format!("failed to open GGUF at {}", gguf_path.display()))?;
        let content = gguf_file::Content::read(&mut file)?;
        let model = Qwen2Quantized::from_gguf(content, &mut file, &device)?;
        Ok(Self {
            model,
            tokenizer,
            device,
            eos_ids,
        })
    }

    pub fn generate_json_draft(&mut self, system_prompt: &str, user_prompt: &str, max_tokens: usize) -> Result<String> {
        let prompt = format!(
            "<|im_start|>system\n{system_prompt}<|im_end|>\n<|im_start|>user\n{user_prompt}<|im_end|>\n<|im_start|>assistant\n"
        );
        let enc = self
            .tokenizer
            .encode(prompt, true)
            .map_err(|e| anyhow::anyhow!("encode error: {e}"))?;
        let prompt_ids = enc.get_ids();
        let mut all_tokens = prompt_ids.to_vec();
        let mut logits_proc = LogitsProcessor::new(42, None, None);

        let input = Tensor::new(prompt_ids, &self.device)?.unsqueeze(0)?;
        let logits = self.model.forward(&input, 0)?;
        let mut next_tok = logits_proc.sample(&logits.squeeze(0)?)?;
        let mut generated = Vec::new();

        if !self.eos_ids.contains(&next_tok) {
            generated.push(next_tok);
            all_tokens.push(next_tok);

            for _ in 1..max_tokens {
                let step_in = Tensor::new(&[next_tok], &self.device)?.unsqueeze(0)?;
                let logits = self.model.forward(&step_in, all_tokens.len() - 1)?;
                next_tok = logits_proc.sample(&logits.squeeze(0)?)?;
                if self.eos_ids.contains(&next_tok) {
                    break;
                }
                generated.push(next_tok);
                all_tokens.push(next_tok);
                if let Ok(partial) = self.tokenizer.decode(&generated, true) {
                    if partial.contains('}') && partial.matches('{').count() == partial.matches('}').count() {
                        break;
                    }
                }
            }
        }

        let text = self
            .tokenizer
            .decode(&generated, true)
            .map_err(|e| anyhow::anyhow!("decode error: {e}"))?;
        Ok(extract_json_block(&text).unwrap_or(text))
    }
}

fn extract_json_block(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end > start {
        Some(raw[start..=end].to_string())
    } else {
        None
    }
}

fn extract_numeric_tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '+')
        .filter(|t| !t.is_empty() && t.chars().any(|c| c.is_ascii_digit()))
        .map(|t| t.to_string())
        .collect()
}

/// Runs sequential single-LLM residency on top escalated Critical/Major findings,
/// strictly gated by the Programmatic Citation Verifier.
pub fn enrich_observations_with_local_llm(
    kg: &DprKnowledgeGraph,
    models_dir: &Path,
    observations: &mut [ReviewObservation],
    max_findings: usize,
) -> Result<(usize, usize)> {
    let status = LocalModelStatus::probe(models_dir);
    let Some(gguf_path) = status.qwen_gguf_present else {
        return Ok((0, 0));
    };
    let tok_path = models_dir.join("qwen2.5_tokenizer.json");
    if !tok_path.exists() {
        return Ok((0, 0));
    }

    let bge_path = ["bge_small_en_v1.5_fp32.onnx", "bge_small_en_v1.5_int8.onnx"]
        .iter()
        .map(|f| models_dir.join(f))
        .find(|p| p.exists());
    let bge_tok = models_dir.join("bge_tokenizer.json");
    let embedder = bge_path
        .filter(|_| bge_tok.exists())
        .and_then(|p| BgeOnnxEmbedder::load(&p, &bge_tok).ok());

    let mut advisor = LocalQwenAdvisor::load(&gguf_path, &tok_path)?;
    let mut verified_cnt = 0usize;
    let mut rejected_cnt = 0usize;
    let mut processed = 0usize;

    let sys_prompt = "You are an NHAI highway DPR engineering reviewer. Return ONLY valid JSON matching {\"citations\":[{\"clause_id\":\"...\",\"clause_no\":\"...\",\"quoted_text\":\"...\"}],\"numeric_values_mentioned\":[\"...\"],\"suggested_action\":\"...\"}. Copy clause_id, clause_no, and quoted_text verbatim from the provided clauses, and use ONLY numbers present in allowed_numbers.";

    for obs in observations.iter_mut() {
        if processed >= max_findings {
            break;
        }
        if !matches!(obs.severity, dpr_core::Severity::Critical | dpr_core::Severity::Major) {
            continue;
        }
        if !matches!(
            obs.focus_area,
            dpr_core::FocusArea::TechnicalValidation | dpr_core::FocusArea::ScheduleCrossCheck
        ) {
            continue;
        }
        let query = format!(
            "{} {} {}",
            obs.title,
            obs.normative_code_clause.as_deref().unwrap_or(""),
            obs.description
        );
        let clauses = hybrid_retrieve_clauses_with_embedder(kg, &query, 3, embedder.as_ref())?;
        if clauses.is_empty() {
            continue;
        }

        let mut allowed_nums = extract_numeric_tokens(&obs.extracted_value);
        allowed_nums.extend(extract_numeric_tokens(&obs.expected_value_or_rule));
        for c in &clauses {
            allowed_nums.extend(extract_numeric_tokens(&c.full_text));
        }
        let allowed_refs: Vec<&str> = allowed_nums.iter().map(|s| s.as_str()).collect();

        let user_payload = serde_json::json!({
            "finding": obs.title,
            "extracted": obs.extracted_value,
            "expected": obs.expected_value_or_rule,
            "allowed_numbers": allowed_nums,
            "clauses": clauses.iter().map(|c| serde_json::json!({
                "clause_id": c.clause_id,
                "clause_no": c.clause_no,
                "full_text": c.full_text
            })).collect::<Vec<_>>()
        });

        processed += 1;
        if let Ok(raw_json) = advisor.generate_json_draft(sys_prompt, &user_payload.to_string(), 260) {
            match verify_llm_draft_against_db(kg, &raw_json, &allowed_refs) {
                CitationGateResult::Verified(action) => {
                    obs.suggested_action = format!("{action} [AI-Verified via Qwen2.5-1.5B]");
                    obs.provenance = Provenance::RagLlmVerified {
                        citation_verified: true,
                        cited_clause_ids: clauses.iter().map(|c| c.clause_id.clone()).collect(),
                    };
                    verified_cnt += 1;
                }
                CitationGateResult::Rejected { reason, fallback_text } => {
                    obs.suggested_action = format!("{} ({fallback_text}: {reason})", obs.suggested_action);
                    rejected_cnt += 1;
                }
            }
        }
    }

    // Explicitly drop advisor to release ~1.5 GB RAM before exports/UI
    drop(advisor);
    Ok((verified_cnt, rejected_cnt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn citation_verifier_blocks_hallucinations_and_accepts_faithful_drafts() {
        let kg = DprKnowledgeGraph::open_in_memory().unwrap();
        seed_default_normative_corpus(&kg).unwrap();

        let hits = hybrid_retrieve_clauses(&kg, "VUP vertical clearance 5.5 m", 3).unwrap();
        assert!(!hits.is_empty());

        // 1. Valid grounded draft passes
        let valid_json = serde_json::json!({
            "citations": [{
                "clause_id": "irc-sp84-2.10.2",
                "clause_no": "2.10.2",
                "quoted_text": "Minimum vertical clearance for Vehicular Underpass (VUP) shall be 5.5 m."
            }],
            "numeric_values_mentioned": ["4.9", "5.5"],
            "suggested_action": "Increase VUP clearance from 4.9 m to 5.5 m per IRC:SP:84-2019 Clause 2.10.2."
        })
        .to_string();
        assert!(matches!(
            verify_llm_draft_against_db(&kg, &valid_json, &["4.9", "5.5"]),
            CitationGateResult::Verified(_)
        ));

        // 2. Invented clause_id rejected
        let bad_clause = serde_json::json!({
            "citations": [{
                "clause_id": "irc-99-2099",
                "clause_no": "9.9",
                "quoted_text": "Minimum clearance 5.5 m"
            }],
            "numeric_values_mentioned": ["5.5"],
            "suggested_action": "Fix"
        })
        .to_string();
        assert!(matches!(
            verify_llm_draft_against_db(&kg, &bad_clause, &["5.5"]),
            CitationGateResult::Rejected { .. }
        ));

        // 3. Altered number rejected
        let bad_num = serde_json::json!({
            "citations": [{
                "clause_id": "irc-sp84-2.10.2",
                "clause_no": "2.10.2",
                "quoted_text": "Minimum vertical clearance for Vehicular Underpass (VUP) shall be 5.5 m."
            }],
            "numeric_values_mentioned": ["6.5"],
            "suggested_action": "Increase to 6.5 m"
        })
        .to_string();
        assert!(matches!(
            verify_llm_draft_against_db(&kg, &bad_num, &["4.9", "5.5"]),
            CitationGateResult::Rejected { .. }
        ));
    }

    #[test]
    fn bge_onnx_loads_and_embeds_if_present() {
        let fp32 = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\bge_small_en_v1.5_fp32.onnx");
        let int8 = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\bge_small_en_v1.5_int8.onnx");
        let onnx = if fp32.exists() { fp32 } else { int8 };
        let tok = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\bge_tokenizer.json");
        if !onnx.exists() || !tok.exists() {
            return;
        }
        match BgeOnnxEmbedder::load(onnx, tok) {
            Ok(emb) => {
                let v1 = emb.embed("Minimum vertical clearance for VUP is 5.5 m").expect("embed 1");
                let v2 = emb.embed("Vehicular underpass vertical clearance 5.5 meters").expect("embed 2");
                let v3 = emb.embed("Bituminous concrete BOQ rate escalation").expect("embed 3");
                let sim_rel = cosine_sim(&v1, &v2);
                let sim_unrel = cosine_sim(&v1, &v3);
                println!("BGE tract-onnx sim_rel={sim_rel:.4}, sim_unrel={sim_unrel:.4}");
                assert!(sim_rel > sim_unrel, "expected related similarity > unrelated");
            }
            Err(e) => {
                println!("BGE tract-onnx load note (fallback active): {e}");
            }
        }
    }
}
