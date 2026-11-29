use anyhow::{Context, Result};
use calamine::{open_workbook_auto, Data, Reader};
use dpr_core::{
    ChainageBasis, ChainageParser, DprDocumentRole, HighwaySide, SourceFormat, StructureKind,
    StructureResolver,
};
use dpr_kg::{
    BoqItemRecord, ChainageSegmentRecord, DesignParamRecord, DocumentRecord, DprKnowledgeGraph,
    PageRecord, StructureRecord,
};
use lopdf::Document as LopdfDoc;
use pdfium_render::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestOptions {
    pub max_pdf_size_mb: u64,
    pub max_pages_per_pdf: Option<usize>,
    pub pdfium_dll_path: Option<PathBuf>,
    pub crops_dir: Option<PathBuf>,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            max_pdf_size_mb: 500,
            max_pages_per_pdf: None,
            pdfium_dll_path: None,
            crops_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredFile {
    pub doc_id: String,
    pub path: PathBuf,
    pub filename: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub role: DprDocumentRole,
    pub source_format: SourceFormat,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IngestSummary {
    pub files_discovered: usize,
    pub files_ingested: usize,
    pub pages_extracted: usize,
    pub pages_needing_ocr: usize,
    pub chainage_segments_extracted: usize,
    pub structures_extracted: usize,
    pub boq_items_extracted: usize,
    pub excel_formula_errors: usize,
    pub design_params_extracted: usize,
    pub skipped_files: Vec<String>,
}

pub fn classify_document_role(path: &Path) -> DprDocumentRole {
    let p = path.to_string_lossy().to_ascii_lowercase();
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if fname.contains("schedule a") || fname.contains("schedule-a") || fname.contains("schedule_a") {
        DprDocumentRole::ScheduleA
    } else if fname.contains("schedule b") || fname.contains("schedule-b") || fname.contains("schedule_b") {
        DprDocumentRole::ScheduleB
    } else if fname.contains("schedule c") || fname.contains("schedule-c") || fname.contains("schedule_c") {
        DprDocumentRole::ScheduleC
    } else if fname.contains("schedule d") || fname.contains("schedule-d") || fname.contains("schedule_d") {
        DprDocumentRole::ScheduleD
    } else if fname.contains("tcs") || p.contains("typical cross") {
        DprDocumentRole::DrawingTcs
    } else if fname.contains("curve report") || fname.contains("alignment") {
        DprDocumentRole::AlignmentData
    } else if fname.contains("road furniture") {
        DprDocumentRole::DrawingRoadFurniture
    } else if fname.contains("plan & profile") || fname.contains("plan and profile") {
        DprDocumentRole::DrawingPlanProfile
    } else if fname.contains("gad") {
        DprDocumentRole::DrawingGad
    } else if fname.contains("cost estimate") || fname.contains("boq") {
        DprDocumentRole::BoqCostEstimate
    } else if fname.contains("pavement") {
        DprDocumentRole::DesignReportVol2
    } else if fname.contains("traffic") || fname.contains("survey") || fname.contains("geotech") {
        DprDocumentRole::SurveyInvestigation
    } else if fname.contains("main report") || fname.contains("draft dpr") {
        DprDocumentRole::MainReportVol1
    } else if fname.contains("patsc") && fname.ends_with(".pptx") {
        DprDocumentRole::PresentationPatsc
    } else if fname.contains("esia") || fname.contains("forest") || fname.contains("clearance") {
        DprDocumentRole::EsiaClearance
    } else {
        DprDocumentRole::Unknown
    }
}

pub fn detect_source_format(path: &Path) -> Option<SourceFormat> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => Some(SourceFormat::PdfDigital),
        "xlsx" | "xls" => Some(SourceFormat::Xlsx),
        "csv" => Some(SourceFormat::Csv),
        "pptx" => Some(SourceFormat::Pptx),
        "kmz" => Some(SourceFormat::Kmz),
        "png" | "jpg" | "jpeg" | "tif" | "tiff" => Some(SourceFormat::RasterImage),
        _ => None,
    }
}

fn compute_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn discover_dpr_files(root: &Path) -> Result<Vec<DiscoveredFile>> {
    let mut out = Vec::new();
    for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        let Some(source_format) = detect_source_format(&path) else {
            continue;
        };
        let filename = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let sha256 = compute_sha256(&path)?;
        let role = classify_document_role(&path);
        out.push(DiscoveredFile {
            doc_id: Uuid::new_v4().to_string(),
            path,
            filename,
            sha256,
            size_bytes,
            role,
            source_format,
        });
    }
    out.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(out)
}

pub fn ingest_directory(
    root: &Path,
    kg: &DprKnowledgeGraph,
    opts: &IngestOptions,
) -> Result<IngestSummary> {
    ingest_directory_with_progress(root, kg, opts, |_, _, _| {})
}

pub fn ingest_directory_with_progress<F>(
    root: &Path,
    kg: &DprKnowledgeGraph,
    opts: &IngestOptions,
    mut on_file: F,
) -> Result<IngestSummary>
where
    F: FnMut(usize, usize, &str),
{
    let files = discover_dpr_files(root)?;
    let total_files = files.len();
    eprintln!("[Ingest] discovered {total_files} files");
    let mut summary = IngestSummary {
        files_discovered: total_files,
        ..Default::default()
    };

    let pdfium = opts.pdfium_dll_path.as_ref().and_then(|dll| {
        if dll.exists() {
            eprintln!("[Ingest] binding pdfium at {}", dll.display());
            let res = Pdfium::bind_to_library(dll).ok().map(Pdfium::new);
            eprintln!("[Ingest] pdfium bind ok={}", res.is_some());
            res
        } else {
            None
        }
    });

    for (idx, f) in files.iter().enumerate() {
        on_file(idx + 1, total_files, &f.filename);
        eprintln!("[Ingest] processing {} ({:?}, {} MB)...", f.filename, f.source_format, f.size_bytes / (1024 * 1024));
        let size_mb = f.size_bytes / (1024 * 1024);
        if matches!(f.source_format, SourceFormat::PdfDigital)
            && pdfium.is_none()
            && size_mb > opts.max_pdf_size_mb
        {
            summary.skipped_files.push(format!(
                "{} ({size_mb} MB > max {} MB without pdfium.dll)",
                f.filename, opts.max_pdf_size_mb
            ));
            continue;
        }

        match f.source_format {
            SourceFormat::PdfDigital => {
                let res = if let Some(ref pdf_engine) = pdfium {
                    ingest_pdf_with_pdfium(
                        pdf_engine,
                        &f,
                        kg,
                        opts.max_pages_per_pdf,
                        opts.crops_dir.as_deref(),
                        &mut summary,
                    )
                } else {
                    ingest_pdf_file(&f, kg, opts.max_pages_per_pdf, &mut summary)
                };
                if let Err(e) = res {
                    summary
                        .skipped_files
                        .push(format!("{} (PDF error: {e})", f.filename));
                } else {
                    summary.files_ingested += 1;
                }
            }
            SourceFormat::Xlsx => {
                if let Err(e) = ingest_xlsx_file(&f, kg, &mut summary) {
                    summary
                        .skipped_files
                        .push(format!("{} (XLSX error: {e})", f.filename));
                } else {
                    summary.files_ingested += 1;
                }
            }
            SourceFormat::Pptx | SourceFormat::Kmz | SourceFormat::Csv | SourceFormat::RasterImage => {
                // Record document inventory presence for completeness checking (CMP-INV-01)
                kg.insert_document(&DocumentRecord {
                    doc_id: f.doc_id.clone(),
                    filename: f.filename.clone(),
                    sha256: f.sha256.clone(),
                    role: f.role,
                    source_format: f.source_format,
                    page_count: 1,
                    is_scanned: matches!(f.source_format, SourceFormat::RasterImage),
                })?;
                summary.files_ingested += 1;
            }
            _ => {}
        }
    }

    Ok(summary)
}

fn ingest_pdf_file(
    f: &DiscoveredFile,
    kg: &DprKnowledgeGraph,
    max_pages: Option<usize>,
    summary: &mut IngestSummary,
) -> Result<()> {
    let doc = LopdfDoc::load(&f.path)
        .with_context(|| format!("lopdf failed to load {}", f.path.display()))?;
    let pages = doc.get_pages();
    let total_pages = pages.len() as u32;
    let mut page_nums: Vec<u32> = pages.keys().copied().collect();
    page_nums.sort_unstable();
    if let Some(cap) = max_pages {
        page_nums.truncate(cap);
    }

    let mut extracted_pages = Vec::with_capacity(page_nums.len());
    let mut scanned_pages = 0usize;
    for pno in &page_nums {
        let text = doc.extract_text(&[*pno]).unwrap_or_default();
        let trimmed_len = text.trim().chars().count();
        let ocr_used = trimmed_len < 40;
        if ocr_used {
            scanned_pages += 1;
        }
        extracted_pages.push((*pno, ocr_used, text));
    }

    let is_scanned = !extracted_pages.is_empty() && scanned_pages * 2 > extracted_pages.len();
    kg.insert_document(&DocumentRecord {
        doc_id: f.doc_id.clone(),
        filename: f.filename.clone(),
        sha256: f.sha256.clone(),
        role: f.role,
        source_format: if is_scanned {
            SourceFormat::PdfScanned
        } else {
            SourceFormat::PdfDigital
        },
        page_count: total_pages,
        is_scanned,
    })?;

    for (pno, ocr_used, text) in &extracted_pages {
        summary.pages_extracted += 1;
        if *ocr_used {
            summary.pages_needing_ocr += 1;
        }
        kg.insert_page(&PageRecord {
            doc_id: f.doc_id.clone(),
            page_no: *pno,
            ocr_used: *ocr_used,
            mean_ocr_conf: if *ocr_used { 0.0 } else { 1.0 },
            text_content: text.clone(),
        })?;

        extract_page_domain_entities(f, *pno, text, kg, summary)?;
    }

    Ok(())
}

fn ingest_pdf_with_pdfium(
    pdfium: &Pdfium,
    f: &DiscoveredFile,
    kg: &DprKnowledgeGraph,
    max_pages: Option<usize>,
    crops_dir: Option<&Path>,
    summary: &mut IngestSummary,
) -> Result<()> {
    let doc = pdfium
        .load_pdf_from_file(&f.path, None)
        .map_err(|e| anyhow::anyhow!("pdfium load error: {e:?}"))?;
    let total_pages = doc.pages().len() as u32;
    let limit = max_pages.unwrap_or(usize::MAX).min(total_pages as usize);

    let mut extracted_pages = Vec::with_capacity(limit);
    let mut scanned_pages = 0usize;
    let is_drawing = matches!(
        f.role,
        DprDocumentRole::DrawingTcs
            | DprDocumentRole::DrawingPlanProfile
            | DprDocumentRole::DrawingRoadFurniture
            | DprDocumentRole::DrawingGad
    );
    if is_drawing {
        if let Some(dir) = crops_dir {
            std::fs::create_dir_all(dir)?;
        }
    }

    let safe_prefix: String = f
        .filename
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(18)
        .collect();

    for idx in 0..limit {
        let pno = (idx + 1) as u32;
        let page = doc
            .pages()
            .get(idx as u16)
            .map_err(|e| anyhow::anyhow!("pdfium page error: {e:?}"))?;
        let text = page.text().map(|t| t.all()).unwrap_or_default();
        let trimmed_len = text.trim().chars().count();
        let ocr_used = trimmed_len < 40;
        if ocr_used {
            scanned_pages += 1;
        }
        // Render first 2 drawing pages per atlas to PNG crops for HITL inspection
        if is_drawing && idx < 2 {
            if let Some(dir) = crops_dir {
                if let Ok(rendered) = page.render_with_config(
                    &PdfRenderConfig::new().set_target_width(1200),
                ) {
                    let img = rendered.as_image();
                    let crop_path = dir.join(format!("{safe_prefix}_p{pno}.png"));
                    let _ = img.save(&crop_path);
                }
            }
        }
        extracted_pages.push((pno, ocr_used, text));
    }

    let is_scanned = !extracted_pages.is_empty() && scanned_pages * 2 > extracted_pages.len();
    kg.insert_document(&DocumentRecord {
        doc_id: f.doc_id.clone(),
        filename: f.filename.clone(),
        sha256: f.sha256.clone(),
        role: f.role,
        source_format: if is_scanned {
            SourceFormat::PdfScanned
        } else {
            SourceFormat::PdfDigital
        },
        page_count: total_pages,
        is_scanned,
    })?;

    for (pno, ocr_used, text) in &extracted_pages {
        summary.pages_extracted += 1;
        if *ocr_used {
            summary.pages_needing_ocr += 1;
        }
        kg.insert_page(&PageRecord {
            doc_id: f.doc_id.clone(),
            page_no: *pno,
            ocr_used: *ocr_used,
            mean_ocr_conf: if *ocr_used { 0.0 } else { 1.0 },
            text_content: text.clone(),
        })?;

        extract_page_domain_entities(f, *pno, text, kg, summary)?;
    }

    Ok(())
}

fn extract_page_domain_entities(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    // 1. Project chainage extents & length mentions (Vol1, Schedule A, Schedule B)
    extract_project_extents(f, page_no, text, kg, summary)?;

    // 2. TCS schedule rows (TCS Schedule PDF & Schedule B)
    if matches!(
        f.role,
        DprDocumentRole::DrawingTcs | DprDocumentRole::ScheduleB
    ) {
        extract_tcs_rows(f, page_no, text, kg, summary)?;
    }

    // 3. Structures in Schedule B (VUP, LVUP, SVUP, VOP, PUP, Minor/Major Bridge, Canal Syphon)
    if matches!(f.role, DprDocumentRole::ScheduleB) {
        extract_schedule_b_structures(f, page_no, text, kg, summary)?;
    }

    // 4. Schedule D Deviation in Design Speed & total checks
    if matches!(f.role, DprDocumentRole::ScheduleD) {
        extract_schedule_d_deviations(f, page_no, text, kg, summary)?;
    }

    // 5. Cited IRC / MoRTH code references across text pages
    extract_code_citations(f, page_no, text, kg, summary)?;

    // 6. Schedule C Project Facilities inventory
    if matches!(f.role, DprDocumentRole::ScheduleC) {
        extract_schedule_c_facilities(f, page_no, text, kg, summary)?;
    }

    Ok(())
}

fn extract_schedule_c_facilities(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    let lower = text.to_ascii_lowercase();
    let facilities = [
        ("Toll Plaza", &["toll plaza"][..]),
        ("Highway Lighting", &["highway lighting", "high mast lighting", "street light"]),
        ("Road Signs & Furniture", &["road signs", "roadside furniture"]),
        ("Truck Lay-by / Bus Bay", &["truck lay", "bus bay"]),
        ("Ambulance / Patrol / ATMS", &["ambulance", "atms", "highway patrol"]),
    ];
    for (label, pats) in facilities {
        if pats.iter().any(|p| lower.contains(p)) {
            kg.insert_design_param(&DesignParamRecord {
                doc_id: f.doc_id.clone(),
                source_role: DprDocumentRole::ScheduleC,
                param_name: "schedule_c_facility".into(),
                value_num: None,
                value_text: label.to_string(),
                unit: None,
                chainage_mm: None,
                code_ref_cited: Some("Schedule-C Project Facilities".into()),
                page_no,
            })?;
            summary.design_params_extracted += 1;
        }
    }
    Ok(())
}

fn extract_project_extents(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    static DESIGN_RANGE_RE: OnceLock<Regex> = OnceLock::new();
    static EXISTING_RANGE_RE: OnceLock<Regex> = OnceLock::new();
    static LEN_KM_RE: OnceLock<Regex> = OnceLock::new();

    let d_re = DESIGN_RANGE_RE.get_or_init(|| {
        Regex::new(r"(?is)design\s*ch(?:ainage)?\.?\s*(?:km\.?)?\s*(\d{1,4}\s*[+/]\s*\d{1,3}(?:\.\d+)?)\s*(?:km)?\s*to\s*(?:design\s*ch(?:ainage)?\.?)?\s*(?:km\.?)?\s*(\d{1,4}\s*[+/]\s*\d{1,3}(?:\.\d+)?)").unwrap()
    });
    if let Some(c) = d_re.captures(text) {
        if let (Ok(s), Ok(e)) = (ChainageParser::parse_mm(&c[1]), ChainageParser::parse_mm(&c[2])) {
            if e > s {
                kg.insert_design_param(&DesignParamRecord {
                    doc_id: f.doc_id.clone(),
                    source_role: f.role,
                    param_name: "project_design_extent_m".into(),
                    value_num: Some((e - s) as f64 / 1000.0),
                    value_text: format!("{} to {}", &c[1], &c[2]),
                    unit: Some("m".into()),
                    chainage_mm: Some(s),
                    code_ref_cited: None,
                    page_no,
                })?;
                summary.design_params_extracted += 1;
            }
        }
    }

    let ex_re = EXISTING_RANGE_RE.get_or_init(|| {
        Regex::new(r"(?is)(?:from\s*)?(?:existing\s*chainage|km)\s*(\d{1,4}\s*[+/]\s*\d{1,3})\s*to\s*(?:km)?\s*(\d{1,4}\s*[+/]\s*\d{1,3})").unwrap()
    });
    if let Some(c) = ex_re.captures(text) {
        if let (Ok(s), Ok(e)) = (ChainageParser::parse_mm(&c[1]), ChainageParser::parse_mm(&c[2])) {
            if e > s {
                kg.insert_design_param(&DesignParamRecord {
                    doc_id: f.doc_id.clone(),
                    source_role: f.role,
                    param_name: "project_existing_extent_m".into(),
                    value_num: Some((e - s) as f64 / 1000.0),
                    value_text: format!("{} to {}", &c[1], &c[2]),
                    unit: Some("m".into()),
                    chainage_mm: Some(s),
                    code_ref_cited: None,
                    page_no,
                })?;
                summary.design_params_extracted += 1;
            }
        }
    }

    let len_re = LEN_KM_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:total\s+length|project\s+length|existing\s+length[^0-9]{0,20})\D{0,25}(\d{1,3}\.\d{1,3})\s*km").unwrap()
    });
    if let Some(c) = len_re.captures(text) {
        if let Ok(km) = c[1].parse::<f64>() {
            kg.insert_design_param(&DesignParamRecord {
                doc_id: f.doc_id.clone(),
                source_role: f.role,
                param_name: "declared_project_length_km".into(),
                value_num: Some(km),
                value_text: c[0].to_string(),
                unit: Some("km".into()),
                chainage_mm: None,
                code_ref_cited: None,
                page_no,
            })?;
            summary.design_params_extracted += 1;
        }
    }

    Ok(())
}

fn extract_tcs_rows(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    static TCS_ROW_RE: OnceLock<Regex> = OnceLock::new();
    // Matches sequence: <sr> <from_ch> <to_ch> <len> <TCS-XX>
    let re = TCS_ROW_RE.get_or_init(|| {
        Regex::new(r"(?m)^\s*\d{1,3}\s+(\d{1,4}\+\d{3}(?:\.\d+)?)\s+(\d{1,4}\+\d{3}(?:\.\d+)?)\s+(\d+(?:\.\d+)?)\s+(TCS[-\s]*\d+[A-Z]?)").unwrap()
    });
    // Also handle multi-line PDF extraction where cells are on separate lines
    let normalized = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let mut matched_any = false;
    for cap in re.captures_iter(text) {
        matched_any = true;
        if let (Ok(s), Ok(e)) = (ChainageParser::parse_mm(&cap[1]), ChainageParser::parse_mm(&cap[2])) {
            kg.insert_chainage_segment(&ChainageSegmentRecord {
                doc_id: f.doc_id.clone(),
                source_role: f.role,
                basis: ChainageBasis::Design,
                start_mm: s,
                end_mm: e,
                lane_config: Some("4-Lane".into()),
                tcs_type: Some(cap[4].replace(' ', "").to_ascii_uppercase()),
                side: HighwaySide::Both,
                terrain: None,
                design_speed_kmh: None,
                carriageway_w_m: None,
                paved_shoulder_w_m: None,
                median_w_m: None,
                row_w_m: None,
                page_no,
                raw_text: cap[0].to_string(),
            })?;
            summary.chainage_segments_extracted += 1;
        }
    }

    if !matched_any {
        static TCS_FLAT_RE: OnceLock<Regex> = OnceLock::new();
        let flat_re = TCS_FLAT_RE.get_or_init(|| {
            Regex::new(r"\b\d{1,3}\s+(\d{2,4}\+\d{3})\s+(\d{2,4}\+\d{3})\s+(\d{1,5})\s+(TCS[-\s]*\d+[A-Z]?)\b").unwrap()
        });
        for cap in flat_re.captures_iter(&normalized) {
            if let (Ok(s), Ok(e)) = (
                ChainageParser::parse_mm(&cap[1]),
                ChainageParser::parse_mm(&cap[2]),
            ) {
                kg.insert_chainage_segment(&ChainageSegmentRecord {
                    doc_id: f.doc_id.clone(),
                    source_role: f.role,
                    basis: ChainageBasis::Design,
                    start_mm: s,
                    end_mm: e,
                    lane_config: Some("4-Lane".into()),
                    tcs_type: Some(cap[4].replace(' ', "").to_ascii_uppercase()),
                    side: HighwaySide::Both,
                    terrain: None,
                    design_speed_kmh: None,
                    carriageway_w_m: None,
                    paved_shoulder_w_m: None,
                    median_w_m: None,
                    row_w_m: None,
                    page_no,
                    raw_text: cap[0].to_string(),
                })?;
                summary.chainage_segments_extracted += 1;
            }
        }
    }
    Ok(())
}

fn detect_section_structure_kind(text: &str) -> Option<StructureKind> {
    let u = text.to_ascii_uppercase();
    if u.contains("2.9.1 VEHICLE OVERPASS") {
        Some(StructureKind::Vop)
    } else if u.contains("2.9.2 VEHICLE UNDERPASS") {
        Some(StructureKind::Vup)
    } else if u.contains("2.9.3 LIGHT VEHICLE UNDERPASS") {
        Some(StructureKind::Lvup)
    } else if u.contains("2.9.4 SMALL VEHICLE UNDERPASS") {
        Some(StructureKind::Svup)
    } else if u.contains("2.9.5 CATTLE/ PEDESTRIAN") || u.contains("PEDESTRIAN UNDERPASS") {
        Some(StructureKind::Pup)
    } else if u.contains("MAJOR BRIDGE") {
        Some(StructureKind::MajorBridge)
    } else if u.contains("MINOR BRIDGE") {
        Some(StructureKind::MinorBridge)
    } else if u.contains("CANAL SYPHON") {
        Some(StructureKind::CulvertBox)
    } else if u.contains("BOX CULVERT") {
        Some(StructureKind::CulvertBox)
    } else if u.contains("PIPE CULVERT") {
        Some(StructureKind::CulvertPipe)
    } else {
        None
    }
}

fn extract_schedule_b_structures(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    let Some(section_kind) = detect_section_structure_kind(text) else {
        return Ok(());
    };
    let flat = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    static STRUCT_ROW_RE: OnceLock<Regex> = OnceLock::new();
    let re = STRUCT_ROW_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,3})\s+(Existing\s*Ch\.?\s*)?(\d{2,4}\+\d{3})\s+[^|]{0,40}?(\d+\s*[xX×]\s*\d+(?:\.\d+)?)").unwrap()
    });

    for cap in re.captures_iter(&flat) {
        let is_existing_ch = cap.get(2).is_some();
        let Ok(ch_mm) = ChainageParser::parse_mm(&cap[3]) else {
            continue;
        };
        let span_raw = cap[4].to_string();
        let span_parsed = StructureResolver::parse_span_arrangement(&span_raw);
        let total_len_m = span_parsed.map(|(_, _, t)| t);
        let num_spans = span_parsed.map(|(n, _, _)| n);

        // If "Existing Ch" appears inside a Design Chainage table, preserve it in struct_label for cross-check flagging
        let label = if is_existing_ch {
            format!("{section_kind:?} #{sr} (Existing Ch {ch})", sr = &cap[1], ch = &cap[3])
        } else {
            format!("{section_kind:?} #{sr}", sr = &cap[1])
        };

        kg.insert_structure(&StructureRecord {
            struct_id: Uuid::new_v4().to_string(),
            doc_id: f.doc_id.clone(),
            canonical_key: StructureResolver::canonical_key(section_kind, ch_mm),
            source_role: f.role,
            kind: section_kind,
            struct_label: label,
            center_mm: ch_mm,
            start_mm: None,
            end_mm: None,
            span_config: Some(span_raw),
            num_spans,
            total_len_m,
            deck_width_m: None,
            vert_clearance_m: None,
            hfl_m: None,
            frl_m: None,
            skew_deg: None,
            page_no,
            drawing_no: None,
            bbox_json: None,
            crop_path: None,
        })?;
        summary.structures_extracted += 1;
    }

    Ok(())
}

fn extract_schedule_d_deviations(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    let flat = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    static DEV_ROW_RE: OnceLock<Regex> = OnceLock::new();
    let re = DEV_ROW_RE.get_or_init(|| {
        Regex::new(r"(?i)\b\d{1,2}\s+(\d{2,4}\+\d{3})\s+(\d{2,4}\+\d{3})\s+(\d{1,5})\s+(\d{2,3})\s*km/h").unwrap()
    });
    for cap in re.captures_iter(&flat) {
        if let (Ok(s), Ok(e), Ok(spd)) = (
            ChainageParser::parse_mm(&cap[1]),
            ChainageParser::parse_mm(&cap[2]),
            cap[4].parse::<f64>(),
        ) {
            kg.insert_chainage_segment(&ChainageSegmentRecord {
                doc_id: f.doc_id.clone(),
                source_role: DprDocumentRole::ScheduleD,
                basis: ChainageBasis::Design,
                start_mm: s,
                end_mm: e,
                lane_config: None,
                tcs_type: None,
                side: HighwaySide::Both,
                terrain: None,
                design_speed_kmh: Some(spd),
                carriageway_w_m: None,
                paved_shoulder_w_m: None,
                median_w_m: None,
                row_w_m: None,
                page_no,
                raw_text: cap[0].to_string(),
            })?;
            summary.chainage_segments_extracted += 1;
        }
    }

    static TOTAL_LEN_RE: OnceLock<Regex> = OnceLock::new();
    let tot_re = TOTAL_LEN_RE.get_or_init(|| {
        Regex::new(r"(?i)Total\s+Length\s*\(m\)\s*(\d+(?:\s+\d+)?)").unwrap()
    });
    if let Some(cap) = tot_re.captures(&flat) {
        let joined: String = cap[1].chars().filter(|c| !c.is_whitespace()).collect();
        if let Ok(v) = joined.parse::<f64>() {
            kg.insert_design_param(&DesignParamRecord {
                doc_id: f.doc_id.clone(),
                source_role: DprDocumentRole::ScheduleD,
                param_name: "schedule_d_deviation_declared_total_m".into(),
                value_num: Some(v),
                value_text: format!("Total Length (m) {joined}"),
                unit: Some("m".into()),
                chainage_mm: None,
                code_ref_cited: Some("Schedule-D Annexure-II".into()),
                page_no,
            })?;
            summary.design_params_extracted += 1;
        }
    }
    Ok(())
}

fn extract_code_citations(
    f: &DiscoveredFile,
    page_no: u32,
    text: &str,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    static IRC_RE: OnceLock<Regex> = OnceLock::new();
    let re = IRC_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(IRC\s*:\s*(?:SP\s*:\s*)?\d{1,3}(?:-\d{4})?|MoRTH\s*(?:4th|5th)\s*Rev(?:ision)?)\b").unwrap()
    });
    let mut seen = std::collections::HashSet::new();
    for cap in re.captures_iter(text) {
        let normalized = cap[1].replace(' ', "");
        if seen.insert(normalized.clone()) {
            kg.insert_design_param(&DesignParamRecord {
                doc_id: f.doc_id.clone(),
                source_role: f.role,
                param_name: "cited_standard".into(),
                value_num: None,
                value_text: normalized.clone(),
                unit: None,
                chainage_mm: None,
                code_ref_cited: Some(normalized),
                page_no,
            })?;
            summary.design_params_extracted += 1;
        }
    }
    Ok(())
}

fn cell_as_f64(cell: &Data) -> Option<f64> {
    match cell {
        Data::Float(v) => Some(*v),
        Data::Int(v) => Some(*v as f64),
        Data::String(s) => s.trim().replace(',', "").parse::<f64>().ok(),
        _ => None,
    }
}

fn cell_as_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(v) => format!("{v}"),
        Data::Int(v) => format!("{v}"),
        Data::Bool(b) => format!("{b}"),
        Data::Error(e) => format!("{e:?}"),
        Data::DateTime(dt) => format!("{dt}"),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
    }
}

fn ingest_xlsx_file(
    f: &DiscoveredFile,
    kg: &DprKnowledgeGraph,
    summary: &mut IngestSummary,
) -> Result<()> {
    let mut workbook = open_workbook_auto(&f.path)
        .with_context(|| format!("calamine failed to open {}", f.path.display()))?;
    let sheet_names = workbook.sheet_names().to_vec();

    kg.insert_document(&DocumentRecord {
        doc_id: f.doc_id.clone(),
        filename: f.filename.clone(),
        sha256: f.sha256.clone(),
        role: f.role,
        source_format: SourceFormat::Xlsx,
        page_count: sheet_names.len() as u32,
        is_scanned: false,
    })?;

    for (sheet_idx, sheet_name) in sheet_names.iter().enumerate() {
        let Ok(range) = workbook.worksheet_range(sheet_name) else {
            continue;
        };
        let page_no = (sheet_idx + 1) as u32;
        let mut header_map: HashMap<String, usize> = HashMap::new();
        let mut boq_header_found = false;

        for (r_idx, row) in range.rows().enumerate() {
            // Check every cell for Excel formula errors (#VALUE!, #REF!, #DIV/0!, etc.)
            for (c_idx, cell) in row.iter().enumerate() {
                if let Data::Error(err) = cell {
                    kg.insert_boq_item(&BoqItemRecord {
                        doc_id: f.doc_id.clone(),
                        sheet_name: Some(sheet_name.clone()),
                        item_no: format!("R{}C{}", r_idx + 1, c_idx + 1),
                        morth_clause: None,
                        description: format!("Excel formula error in sheet '{sheet_name}'"),
                        unit: String::new(),
                        qty: None,
                        rate_inr: None,
                        amount_inr: None,
                        computed_amount_inr: None,
                        section: sheet_name.clone(),
                        page_no,
                        has_formula_error: true,
                        raw_error: Some(format!("{err:?}")),
                    })?;
                    summary.excel_formula_errors += 1;
                }
            }

            let row_strings: Vec<String> = row.iter().map(cell_as_string).collect();
            let row_lower: Vec<String> = row_strings.iter().map(|s| s.to_ascii_lowercase()).collect();

            // Parse Curve Reports HCR rows (Radius in col 7 like "8696.348m", Start Station in col 9)
            if sheet_name.trim().eq_ignore_ascii_case("HCR") && row_strings.len() >= 10 {
                let rad_str = row_strings[7].trim();
                let st_str = row_strings[9].trim();
                if rad_str.ends_with('m') || rad_str.ends_with('M') {
                    if let Ok(radius_m) = rad_str.trim_end_matches(['m', 'M', ' ']).parse::<f64>() {
                        let ch_mm = ChainageParser::parse_mm(st_str).ok();
                        kg.insert_design_param(&DesignParamRecord {
                            doc_id: f.doc_id.clone(),
                            source_role: f.role,
                            param_name: "horizontal_curve_radius_m".into(),
                            value_num: Some(radius_m),
                            value_text: format!("Curve Sr {} | Ch {} | R={}", row_strings[0], st_str, rad_str),
                            unit: Some("m".into()),
                            chainage_mm: ch_mm,
                            code_ref_cited: Some("IRC:SP:84-2019 Clause 2.9".into()),
                            page_no,
                        })?;
                        summary.design_params_extracted += 1;
                    }
                }
            }

            // Parse Cost Estimate "Lane Configuration" TCS total lengths (TCS-1 -> 19325m, etc.)
            if sheet_name.trim().eq_ignore_ascii_case("Lane Configuration") && row_strings.len() >= 3 {
                let tcs_cell = row_strings[1].trim().to_ascii_uppercase();
                if tcs_cell.starts_with("TCS-") {
                    if let Some(tot_len) = row.get(2).and_then(cell_as_f64) {
                        kg.insert_design_param(&DesignParamRecord {
                            doc_id: f.doc_id.clone(),
                            source_role: f.role,
                            param_name: "tcs_lane_config_len_m".into(),
                            value_num: Some(tot_len),
                            value_text: tcs_cell,
                            unit: Some("m".into()),
                            chainage_mm: None,
                            code_ref_cited: Some("Cost Estimate Lane Configuration".into()),
                            page_no,
                        })?;
                        summary.design_params_extracted += 1;
                    }
                }
            }

            // Detect BOQ / Abstract sheet header row
            if !boq_header_found
                && row_lower.iter().any(|s| s.contains("description"))
                && row_lower.iter().any(|s| s == "rate" || s.contains("rate"))
                && row_lower.iter().any(|s| s.contains("amount"))
            {
                for (i, h) in row_lower.iter().enumerate() {
                    if h.contains("sr") || h == "s. no." {
                        header_map.entry("sr".into()).or_insert(i);
                    } else if h.contains("quant") || h == "qty" {
                        header_map.entry("qty".into()).or_insert(i);
                    } else if h.contains("unit") && !header_map.contains_key("unit") {
                        header_map.insert("unit".into(), i);
                    } else if h.contains("reference") || h.contains("clause") {
                        header_map.entry("ref".into()).or_insert(i);
                    } else if h.contains("description") {
                        header_map.entry("desc".into()).or_insert(i);
                    } else if h == "rate" || (h.contains("rate") && !h.contains("per")) {
                        header_map.entry("rate".into()).or_insert(i);
                    } else if h == "amount" || h.contains("amount") {
                        header_map.entry("amount".into()).or_insert(i);
                    }
                }
                boq_header_found = header_map.contains_key("desc")
                    && header_map.contains_key("rate")
                    && header_map.contains_key("amount");
                continue;
            }

            if boq_header_found {
                let desc = header_map
                    .get("desc")
                    .and_then(|&i| row_strings.get(i))
                    .cloned()
                    .unwrap_or_default();
                let sr = header_map
                    .get("sr")
                    .and_then(|&i| row_strings.get(i))
                    .cloned()
                    .unwrap_or_default();
                let qty = header_map.get("qty").and_then(|&i| row.get(i)).and_then(cell_as_f64);
                let rate = header_map.get("rate").and_then(|&i| row.get(i)).and_then(cell_as_f64);
                let amount = header_map.get("amount").and_then(|&i| row.get(i)).and_then(cell_as_f64);
                let unit = header_map
                    .get("unit")
                    .and_then(|&i| row_strings.get(i))
                    .cloned()
                    .unwrap_or_default();
                let morth_ref = header_map
                    .get("ref")
                    .and_then(|&i| row_strings.get(i))
                    .cloned()
                    .filter(|s| !s.is_empty());

                if !desc.is_empty() && (qty.is_some() || rate.is_some() || amount.is_some()) {
                    let computed = match (qty, rate) {
                        (Some(q), Some(r)) => Some(q * r),
                        _ => None,
                    };
                    kg.insert_boq_item(&BoqItemRecord {
                        doc_id: f.doc_id.clone(),
                        sheet_name: Some(sheet_name.clone()),
                        item_no: if sr.is_empty() {
                            format!("R{}", r_idx + 1)
                        } else {
                            sr
                        },
                        morth_clause: morth_ref,
                        description: desc,
                        unit,
                        qty,
                        rate_inr: rate,
                        amount_inr: amount,
                        computed_amount_inr: computed,
                        section: sheet_name.clone(),
                        page_no,
                        has_formula_error: false,
                        raw_error: None,
                    })?;
                    summary.boq_items_extracted += 1;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_nh753b_roles() {
        assert_eq!(
            classify_document_role(Path::new("Technical Schedules/Schedule B (NH-753B).pdf")),
            DprDocumentRole::ScheduleB
        );
        assert_eq!(
            classify_document_role(Path::new("PATSC Documents/Cost Estimate - Road works (R4).xlsx")),
            DprDocumentRole::BoqCostEstimate
        );
        assert_eq!(
            classify_document_role(Path::new("Typical Cross Sections/TCS Schedule NH-753B.pdf")),
            DprDocumentRole::DrawingTcs
        );
    }
}
