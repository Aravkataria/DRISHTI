use anyhow::Result;
use dpr_core::{ChainageParser, StructureKind, StructureResolver};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tract_onnx::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VisionProfile {
    Win7Cpu4G,
    Win7Cpu8G,
    GpuDev,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisionModelPaths {
    pub doclayout_yolo_onnx: PathBuf,
    pub slanet_onnx: PathBuf,
    pub ppocr_det_onnx: PathBuf,
    pub ppocr_cls_onnx: PathBuf,
    pub ppocr_rec_onnx: PathBuf,
}

impl VisionModelPaths {
    pub fn from_models_dir(dir: &Path) -> Self {
        Self {
            doclayout_yolo_onnx: dir.join("doclayout_yolo_docstructbench_imgsz1024.onnx"),
            slanet_onnx: dir.join("slanet_table_structure.onnx"),
            ppocr_det_onnx: dir.join("ppocrv4_mobile_det.onnx"),
            ppocr_cls_onnx: dir.join("ppocrv4_mobile_cls.onnx"),
            ppocr_rec_onnx: dir.join("ppocrv4_mobile_rec.onnx"),
        }
    }

    pub fn available_models(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.doclayout_yolo_onnx.exists() {
            out.push("DocLayout-YOLO");
        }
        if self.slanet_onnx.exists() {
            out.push("SLANet");
        }
        if self.ppocr_det_onnx.exists() && self.ppocr_rec_onnx.exists() {
            out.push("PP-OCRv4-Mobile");
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutBox {
    pub label: String,
    pub bbox_norm: [f32; 4],
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GadTitleBlock {
    pub drawing_no: Option<String>,
    pub revision: Option<String>,
    pub structure_kind: StructureKind,
    pub structure_label: Option<String>,
    pub chainage_mm: Option<i64>,
    pub span_arrangement_raw: Option<String>,
    pub num_spans: Option<u32>,
    pub total_len_m: Option<f64>,
    pub vert_clearance_m: Option<f64>,
    pub hfl_m: Option<f64>,
    pub frl_m: Option<f64>,
    pub skew_deg: Option<f64>,
    pub mean_ocr_conf: f32,
}

/// Deterministic parser for GAD / TCS / Plan & Profile title blocks and callout text.
pub struct GadTitleBlockParser;

impl GadTitleBlockParser {
    pub fn parse_from_text(text: &str, mean_ocr_conf: f32) -> GadTitleBlock {
        static DRG_RE: OnceLock<Regex> = OnceLock::new();
        static REV_RE: OnceLock<Regex> = OnceLock::new();
        static CLR_RE: OnceLock<Regex> = OnceLock::new();
        static HFL_RE: OnceLock<Regex> = OnceLock::new();
        static FRL_RE: OnceLock<Regex> = OnceLock::new();
        static SKEW_RE: OnceLock<Regex> = OnceLock::new();

        let drg_re = DRG_RE.get_or_init(|| {
            Regex::new(r"(?i)(?:drg\.?|drawing)\s*(?:no\.?|:)?\s*([A-Z0-9\-_/]{4,})").unwrap()
        });
        let rev_re = REV_RE.get_or_init(|| {
            Regex::new(r"(?i)\b(?:rev\.?|revision)\s*[:\-]?\s*(R\d+|[A-Z0-9]{1,3})\b").unwrap()
        });
        let clr_re = CLR_RE.get_or_init(|| {
            Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*m?\s*(?:min\.?\s*)?vertical\s*clearance|vertical\s*clearance\s*[:\-]?\s*(\d+(?:\.\d+)?)\s*m?").unwrap()
        });
        let hfl_re = HFL_RE.get_or_init(|| {
            Regex::new(r"(?i)\bH\.?F\.?L\.?\s*[:=\-]?\s*(\d+(?:\.\d+)?)\b").unwrap()
        });
        let frl_re = FRL_RE.get_or_init(|| {
            Regex::new(r"(?i)\bF\.?R\.?L\.?\s*[:=\-]?\s*(\d+(?:\.\d+)?)\b").unwrap()
        });
        let skew_re = SKEW_RE.get_or_init(|| {
            Regex::new(r"(?i)skew\s*(?:angle)?\s*[:=\-]?\s*(\d+(?:\.\d+)?)\s*(?:deg|°|o)?").unwrap()
        });

        let drawing_no = drg_re.captures(text).map(|c| c[1].to_string());
        let revision = rev_re.captures(text).map(|c| c[1].to_string());
        let chainage_mm = ChainageParser::parse_mm(text).ok();
        let span_parsed = StructureResolver::parse_span_arrangement(text);
        let span_arrangement_raw = span_parsed.map(|(n, l, _)| format!("{n} x {l}"));
        let num_spans = span_parsed.map(|(n, _, _)| n);
        let total_len_m = span_parsed.map(|(_, _, tot)| tot);
        let structure_kind = StructureResolver::classify_label(text, total_len_m);

        let vert_clearance_m = clr_re
            .captures(text)
            .and_then(|c| c.get(1).or_else(|| c.get(2)))
            .and_then(|m| m.as_str().parse::<f64>().ok());
        let hfl_m = hfl_re
            .captures(text)
            .and_then(|c| c[1].parse::<f64>().ok());
        let frl_m = frl_re
            .captures(text)
            .and_then(|c| c[1].parse::<f64>().ok());
        let skew_deg = skew_re
            .captures(text)
            .and_then(|c| c[1].parse::<f64>().ok());

        GadTitleBlock {
            drawing_no,
            revision,
            structure_kind,
            structure_label: None,
            chainage_mm,
            span_arrangement_raw,
            num_spans,
            total_len_m,
            vert_clearance_m,
            hfl_m,
            frl_m,
            skew_deg,
            mean_ocr_conf,
        }
    }

    pub fn is_in_title_block_roi(bbox_norm: [f32; 4]) -> bool {
        let [x0, y0, _x1, _y1] = bbox_norm;
        (x0 >= 0.62 && y0 >= 0.72) || x0 >= 0.78
    }
}

pub type RunnableOnnxModel = std::sync::Arc<TypedRunnableModel>;

/// Pure-Rust PP-OCRv4 Mobile text detector (`tract-onnx`), zero external C++ DLLs.
pub struct PpOcrOnnxDetector {
    det_model: RunnableOnnxModel,
}

impl PpOcrOnnxDetector {
    pub fn load(det_onnx_path: &Path) -> Result<Self> {
        let model = tract_onnx::onnx()
            .model_for_path(det_onnx_path)?
            .with_input_fact(0, f32::fact([1, 3, 640, 640]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Self { det_model: model })
    }

    /// Runs DBNet text-detection heatmap on a 640x640 RGB float buffer (normalized ImageNet)
    /// and returns fraction of pixels above text probability threshold 0.30.
    pub fn detect_text_density_640(&self, rgb_chw_f32: &[f32]) -> Result<f32> {
        if rgb_chw_f32.len() != 3 * 640 * 640 {
            anyhow::bail!("expected 3*640*640 floats, got {}", rgb_chw_f32.len());
        }
        let tensor = tract_onnx::prelude::Tensor::from_shape(&[1, 3, 640, 640], rgb_chw_f32)?;
        let out = self.det_model.run(tvec!(tensor.into()))?;
        let view = out[0].to_plain_array_view::<f32>()?;
        let total = view.len().max(1) as f32;
        let active = view.iter().filter(|&&v| v > 0.30).count() as f32;
        Ok(active / total)
    }

    /// Loads a rendered PDF page PNG, resizes to 640x640 RGB CHW, and runs PP-OCRv4 text detection.
    pub fn detect_text_density_from_image_path(&self, image_path: &Path) -> Result<f32> {
        let img = image::open(image_path)?.to_rgb8();
        let resized = image::imageops::resize(&img, 640, 640, image::imageops::FilterType::Triangle);
        let mean = [0.485_f32, 0.456, 0.406];
        let std = [0.229_f32, 0.224, 0.225];
        let mut chw = vec![0.0_f32; 3 * 640 * 640];
        let hw = 640 * 640;
        for y in 0..640 {
            for x in 0..640 {
                let px = resized.get_pixel(x as u32, y as u32).0;
                let idx = y * 640 + x;
                for c in 0..3 {
                    chw[c * hw + idx] = (px[c] as f32 / 255.0 - mean[c]) / std[c];
                }
            }
        }
        self.detect_text_density_640(&chw)
    }
}

/// Pure-Rust PP-OCRv4 Mobile text orientation classifier (`tract-onnx`).
pub struct PpOcrOnnxClassifier {
    cls_model: RunnableOnnxModel,
}

impl PpOcrOnnxClassifier {
    pub fn load(cls_onnx_path: &Path) -> Result<Self> {
        let model = tract_onnx::onnx()
            .model_for_path(cls_onnx_path)?
            .with_input_fact(0, f32::fact([1, 3, 48, 192]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Self { cls_model: model })
    }

    /// Returns probability that a 48x192 crop is 180-degree rotated.
    pub fn classify_180_prob(&self, rgb_chw_f32: &[f32]) -> Result<f32> {
        anyhow::ensure!(
            rgb_chw_f32.len() == 3 * 48 * 192,
            "expected 3x48x192 CHW float buffer"
        );
        let tensor = tract_onnx::prelude::Tensor::from_shape(&[1, 3, 48, 192], rgb_chw_f32)?;
        let out = self.cls_model.run(tvec!(tensor.into()))?;
        let view = out[0].to_plain_array_view::<f32>()?;
        Ok(view.iter().nth(1).copied().unwrap_or(0.0))
    }
}

/// Pure-Rust PP-OCRv4 Mobile CRNN/SVTR text recognizer (`tract-onnx`).
pub struct PpOcrOnnxRecognizer {
    rec_model: RunnableOnnxModel,
}

impl PpOcrOnnxRecognizer {
    pub fn load(rec_onnx_path: &Path) -> Result<Self> {
        let model = tract_onnx::onnx()
            .model_for_path(rec_onnx_path)?
            .with_input_fact(0, f32::fact([1, 3, 48, 320]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Self { rec_model: model })
    }

    /// Runs CTC recognition logits over a 48x320 normalized crop, returning `(timesteps, vocab_size, top_indices)`.
    pub fn recognize_logits_indices(&self, rgb_chw_f32: &[f32]) -> Result<(usize, usize, Vec<usize>)> {
        anyhow::ensure!(
            rgb_chw_f32.len() == 3 * 48 * 320,
            "expected 3x48x320 CHW float buffer"
        );
        let tensor = tract_onnx::prelude::Tensor::from_shape(&[1, 3, 48, 320], rgb_chw_f32)?;
        let out = self.rec_model.run(tvec!(tensor.into()))?;
        let view = out[0].to_plain_array_view::<f32>()?;
        let shape = view.shape();
        let timesteps = shape.get(1).copied().unwrap_or(0);
        let vocab = shape.get(2).copied().unwrap_or(0);
        let mut indices = Vec::with_capacity(timesteps);
        for t in 0..timesteps {
            let mut best_i = 0;
            let mut best_v = f32::NEG_INFINITY;
            for v in 0..vocab {
                let val = view[[0, t, v]];
                if val > best_v {
                    best_v = val;
                    best_i = v;
                }
            }
            indices.push(best_i);
        }
        Ok((timesteps, vocab, indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gad_title_block_text() {
        let sample = "GAD FOR VUP AT CH. 130+250 | DRG. NO. NHAI/753B/GAD/VUP-01 | REV R2 | SPAN 1 x 20.0 m | 5.50 m MIN. VERTICAL CLEARANCE | SKEW 12 deg";
        let tb = GadTitleBlockParser::parse_from_text(sample, 0.96);
        assert_eq!(tb.drawing_no.as_deref(), Some("NHAI/753B/GAD/VUP-01"));
        assert_eq!(tb.revision.as_deref(), Some("R2"));
        assert_eq!(tb.structure_kind, StructureKind::Vup);
        assert_eq!(tb.chainage_mm, Some(130_250_000));
        assert_eq!(tb.total_len_m, Some(20.0));
        assert_eq!(tb.vert_clearance_m, Some(5.5));
        assert_eq!(tb.skew_deg, Some(12.0));
        assert!(GadTitleBlockParser::is_in_title_block_roi([0.65, 0.75, 0.98, 0.98]));
    }

    #[test]
    fn ppocr_det_loads_and_runs_if_present() {
        let model_path = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\ppocrv4_mobile_det.onnx");
        if !model_path.exists() {
            return;
        }
        let det = PpOcrOnnxDetector::load(model_path).expect("load ppocrv4_mobile_det.onnx");
        let buf = vec![0.5_f32; 3 * 640 * 640];
        let density = det.detect_text_density_640(&buf).expect("run detect_text_density_640");
        assert!((0.0..=1.0).contains(&density));
    }

    #[test]
    fn ppocr_cls_and_rec_load_and_run_if_present() {
        let cls_path = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\ppocrv4_mobile_cls.onnx");
        let rec_path = Path::new(r"C:\Users\LENOVO\Desktop\hackathon_8.0\dist\nhai-dpr-reviewer-win7-x64\models\ppocrv4_mobile_rec.onnx");
        if cls_path.exists() {
            let cls = PpOcrOnnxClassifier::load(cls_path).expect("load ppocrv4_mobile_cls.onnx");
            let buf = vec![0.0_f32; 3 * 48 * 192];
            let prob = cls.classify_180_prob(&buf).expect("run classify_180_prob");
            assert!(prob.is_finite());
        }
        if rec_path.exists() {
            let rec = PpOcrOnnxRecognizer::load(rec_path).expect("load ppocrv4_mobile_rec.onnx");
            let buf = vec![0.0_f32; 3 * 48 * 320];
            let (t, v, idxs) = rec.recognize_logits_indices(&buf).expect("run recognize_logits_indices");
            assert!(t > 0 && v > 0 && idxs.len() == t);
        }
    }
}
