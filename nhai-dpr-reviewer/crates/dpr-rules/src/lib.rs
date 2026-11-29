use anyhow::Result;
use dpr_core::{
    ChainageParser, DprDocumentRole, EvidenceRef, FocusArea, Provenance, ReviewObservation,
    Severity, StructureKind,
};
use dpr_kg::DprKnowledgeGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationSummary {
    pub total_observations: usize,
    pub critical: usize,
    pub major: usize,
    pub minor: usize,
    pub advisory: usize,
}

#[derive(Debug, Clone)]
struct SegRow {
    doc_id: String,
    doc_name: String,
    source_role: String,
    start_mm: i64,
    end_mm: i64,
    tcs_type: Option<String>,
    page_no: u32,
    raw_text: String,
}

pub fn run_all_deterministic_checks(kg: &DprKnowledgeGraph) -> Result<Vec<ReviewObservation>> {
    let mut obs = Vec::new();
    check_mandatory_inventory(kg, &mut obs)?;
    check_superseded_code_editions(kg, &mut obs)?;
    check_project_extents_sch_x_01(kg, &mut obs)?;
    check_tcs_cross_doc_sch_x_04(kg, &mut obs)?;
    check_schedule_c_facilities_sch_x_07(kg, &mut obs)?;
    check_chainage_continuity_cmp_chn_01(kg, &mut obs)?;
    check_schedule_d_deviations_sch_x_08(kg, &mut obs)?;
    check_horizontal_curve_radii_irc_geo_005(kg, &mut obs)?;
    check_structures_and_irc_str(kg, &mut obs)?;
    check_boq_cmp_boq_01(kg, &mut obs)?;

    for o in &obs {
        kg.insert_observation(o)?;
    }
    Ok(obs)
}

pub fn summarize_observations(obs: &[ReviewObservation]) -> ValidationSummary {
    let mut s = ValidationSummary {
        total_observations: obs.len(),
        critical: 0,
        major: 0,
        minor: 0,
        advisory: 0,
    };
    for o in obs {
        match o.severity {
            Severity::Critical => s.critical += 1,
            Severity::Major => s.major += 1,
            Severity::Minor => s.minor += 1,
            Severity::Advisory => s.advisory += 1,
        }
    }
    s
}

fn check_mandatory_inventory(kg: &DprKnowledgeGraph, out: &mut Vec<ReviewObservation>) -> Result<()> {
    let mut stmt = kg
        .conn()
        .prepare("SELECT doc_id, filename, role FROM documents")?;
    let mut present_roles = HashSet::new();
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
    })?;
    for row in rows {
        let (_id, _name, role_json) = row?;
        if let Ok(role) = serde_json::from_str::<DprDocumentRole>(&role_json) {
            present_roles.insert(role);
        }
    }
    if present_roles.is_empty() {
        return Ok(());
    }

    let required = [
        (DprDocumentRole::MainReportVol1, "Draft/Final Main DPR Report (Vol I)", Severity::Critical),
        (DprDocumentRole::DesignReportVol2, "Pavement / Geometric Design Report (Vol II)", Severity::Major),
        (DprDocumentRole::ScheduleA, "Schedule A (Site of the Project)", Severity::Critical),
        (DprDocumentRole::ScheduleB, "Schedule B (Development of Project)", Severity::Critical),
        (DprDocumentRole::ScheduleC, "Schedule C (Project Facilities)", Severity::Major),
        (DprDocumentRole::ScheduleD, "Schedule D (Specifications & Standards)", Severity::Critical),
        (DprDocumentRole::DrawingTcs, "Typical Cross Sections (TCS)", Severity::Major),
        (DprDocumentRole::DrawingPlanProfile, "Plan & Profile Drawings", Severity::Major),
        (DprDocumentRole::BoqCostEstimate, "BOQ / Cost Estimate", Severity::Critical),
        (DprDocumentRole::DrawingGad, "Structure General Arrangement Drawings (GADs)", Severity::Major),
        (DprDocumentRole::EsiaClearance, "ESIA / Forest & Wildlife Clearance Volume", Severity::Major),
    ];

    for (role, label, sev) in required {
        if !present_roles.contains(&role) {
            out.push(ReviewObservation::new_machine(
                FocusArea::CompletenessConsistency,
                sev,
                format!("Missing DPR Document Role: {label}"),
                format!("No ingested document matched role `{role:?}` ({label}) in the submitted DPR bundle."),
                None,
                None,
                "Missing",
                format!("{label} present"),
                Some("NHAI DPR Checklist / Schedule Completeness".into()),
                format!("Verify whether {label} was omitted or bundled inside another volume and request submission if missing."),
                1.0,
                Provenance::DeterministicRule {
                    rule_id: "CMP-INV-01".into(),
                },
                vec![],
            ));
        }
    }
    Ok(())
}

fn check_superseded_code_editions(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    let deprecated = [
        ("IRC:21", "IRC:21-2000", "IRC:112-2020"),
        ("IRC:18", "IRC:18-2000", "IRC:112-2020"),
        ("IRC:37-2012", "IRC:37-2012", "IRC:37-2018"),
        ("IRC:SP:84-2014", "IRC:SP:84-2014", "IRC:SP:84-2019"),
        ("IRC:67-2012", "IRC:67-2012", "IRC:67-2022"),
        ("MORTH 4TH", "MoRTH 4th Revision", "MoRTH 5th Revision (2013)"),
    ];

    let mut stmt = kg.conn().prepare(
        r#"SELECT d.doc_id, d.filename, d.role, dp.value_text, dp.page_no
           FROM design_params dp
           JOIN documents d ON d.doc_id = dp.doc_id
           WHERE dp.param_name = 'cited_standard'"#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, u32>(4)?,
        ))
    })?;

    let mut reported: HashSet<(String, String)> = HashSet::new();
    for row in rows {
        let (doc_id, filename, role_json, cited, page_no) = row?;
        let upper = cited.to_ascii_uppercase();
        for (pat, old_code, new_code) in deprecated {
            if upper.contains(pat) && reported.insert((doc_id.clone(), old_code.to_string())) {
                let role: DprDocumentRole =
                    serde_json::from_str(&role_json).unwrap_or(DprDocumentRole::Unknown);
                out.push(ReviewObservation::new_machine(
                    FocusArea::CompletenessConsistency,
                    Severity::Major,
                    format!("Superseded Standard Cited: {old_code}"),
                    format!(
                        "`{filename}` (page {page_no}) cites `{cited}`, which has been superseded by `{new_code}`."
                    ),
                    None,
                    None,
                    cited.clone(),
                    format!("Use {new_code}"),
                    Some(new_code.to_string()),
                    format!("Update reference and verify design calculations conform to {new_code}."),
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "CMP-COD-01".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: doc_id.clone(),
                        doc_name: filename.clone(),
                        doc_role: role,
                        chapter_or_schedule: None,
                        page_number: page_no,
                        table_or_drawing_ref: None,
                        cell_or_line_ref: None,
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: cited.clone(),
                        chainage_mm: None,
                    }],
                ));
            }
        }
    }
    Ok(())
}

fn check_project_extents_sch_x_01(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    let mut stmt = kg.conn().prepare(
        r#"SELECT d.doc_id, d.filename, d.role, dp.param_name, dp.value_num, dp.value_text, dp.page_no
           FROM design_params dp
           JOIN documents d ON d.doc_id = dp.doc_id
           WHERE dp.param_name IN ('project_design_extent_m', 'project_existing_extent_m', 'declared_project_length_km')"#,
    )?;
    let mut design_extents = Vec::new();
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, u32>(6)?,
        ))
    })?;
    for row in rows {
        let (doc_id, filename, role_json, pname, vnum, vtext, page_no) = row?;
        if pname == "project_design_extent_m" {
            if let Some(len_m) = vnum {
                let role = serde_json::from_str(&role_json).unwrap_or(DprDocumentRole::Unknown);
                design_extents.push((doc_id, filename, role, len_m, vtext, page_no));
            }
        }
    }

    if design_extents.len() >= 2 {
        let (first_id, first_name, first_role, first_len, first_txt, first_p) = &design_extents[0];
        for (doc_id, fname, role, len_m, txt, p) in design_extents.iter().skip(1) {
            if (len_m - first_len).abs() > 50.0 {
                out.push(ReviewObservation::new_machine(
                    FocusArea::ScheduleCrossCheck,
                    Severity::Critical,
                    "Project Design Length Mismatch Across Documents",
                    format!(
                        "`{first_name}` implies {first_len:.1} m ({first_txt}) whereas `{fname}` implies {len_m:.1} m ({txt})."
                    ),
                    None,
                    None,
                    format!("{len_m:.1} m ({fname})"),
                    format!("{first_len:.1} m ± 50 m ({first_name})"),
                    Some("Schedule-A / Schedule-B Alignment Reconciliation".into()),
                    "Reconcile design start/end chainages across Main Report, Schedule A, and Schedule B.",
                    1.0,
                    Provenance::CrossDocumentGraph {
                        check_id: "SCH-X-01".into(),
                    },
                    vec![
                        EvidenceRef {
                            evidence_id: Uuid::new_v4().to_string(),
                            doc_id: first_id.clone(),
                            doc_name: first_name.clone(),
                            doc_role: *first_role,
                            chapter_or_schedule: None,
                            page_number: *first_p,
                            table_or_drawing_ref: None,
                            cell_or_line_ref: None,
                            bbox_norm: None,
                            crop_image_path: None,
                            verbatim_excerpt: first_txt.clone(),
                            chainage_mm: None,
                        },
                        EvidenceRef {
                            evidence_id: Uuid::new_v4().to_string(),
                            doc_id: doc_id.clone(),
                            doc_name: fname.clone(),
                            doc_role: *role,
                            chapter_or_schedule: None,
                            page_number: *p,
                            table_or_drawing_ref: None,
                            cell_or_line_ref: None,
                            bbox_norm: None,
                            crop_image_path: None,
                            verbatim_excerpt: txt.clone(),
                            chainage_mm: None,
                        },
                    ],
                ));
                break;
            }
        }
    }
    Ok(())
}

fn check_tcs_cross_doc_sch_x_04(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    // Compare summed TCS lengths from TCS Schedule PDF against Cost Estimate Lane Configuration sheet
    let mut tcs_pdf_totals: BTreeMap<String, f64> = BTreeMap::new();
    let mut pdf_doc: Option<(String, String)> = None;
    {
        let mut stmt = kg.conn().prepare(
            r#"SELECT cs.doc_id, d.filename, cs.start_mm, cs.end_mm, cs.tcs_type
               FROM chainage_segments cs
               JOIN documents d ON d.doc_id = cs.doc_id
               WHERE cs.tcs_type IS NOT NULL AND cs.source_role LIKE '%DrawingTcs%'"#,
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (doc_id, fname, s, e, tcs) = row?;
            pdf_doc = Some((doc_id, fname));
            *tcs_pdf_totals.entry(tcs).or_insert(0.0) += (e - s) as f64 / 1000.0;
        }
    }

    let mut xl_totals: BTreeMap<String, (f64, String, String, u32)> = BTreeMap::new();
    {
        let mut stmt = kg.conn().prepare(
            r#"SELECT dp.doc_id, d.filename, dp.value_text, dp.value_num, dp.page_no
               FROM design_params dp
               JOIN documents d ON d.doc_id = dp.doc_id
               WHERE dp.param_name = 'tcs_lane_config_len_m' AND dp.value_num IS NOT NULL"#,
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, u32>(4)?,
            ))
        })?;
        for row in rows {
            let (doc_id, fname, tcs, len_m, pno) = row?;
            xl_totals.insert(tcs, (len_m, doc_id, fname, pno));
        }
    }

    if tcs_pdf_totals.is_empty() || xl_totals.is_empty() {
        return Ok(());
    }

    for (tcs, pdf_len) in &tcs_pdf_totals {
        if let Some((xl_len, xl_doc_id, xl_fname, xl_pno)) = xl_totals.get(tcs) {
            if (pdf_len - xl_len).abs() > 1.0 {
                let mut evs = vec![EvidenceRef {
                    evidence_id: Uuid::new_v4().to_string(),
                    doc_id: xl_doc_id.clone(),
                    doc_name: xl_fname.clone(),
                    doc_role: DprDocumentRole::BoqCostEstimate,
                    chapter_or_schedule: Some("Lane Configuration".into()),
                    page_number: *xl_pno,
                    table_or_drawing_ref: Some("Lane Configuration".into()),
                    cell_or_line_ref: Some(tcs.clone()),
                    bbox_norm: None,
                    crop_image_path: None,
                    verbatim_excerpt: format!("{tcs}: {xl_len:.1} m"),
                    chainage_mm: None,
                }];
                if let Some((p_id, p_name)) = &pdf_doc {
                    evs.push(EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: p_id.clone(),
                        doc_name: p_name.clone(),
                        doc_role: DprDocumentRole::DrawingTcs,
                        chapter_or_schedule: Some("TCS Schedule".into()),
                        page_number: 1,
                        table_or_drawing_ref: None,
                        cell_or_line_ref: None,
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: format!("{tcs} summed length: {pdf_len:.1} m"),
                        chainage_mm: None,
                    });
                }
                out.push(ReviewObservation::new_machine(
                    FocusArea::ScheduleCrossCheck,
                    Severity::Critical,
                    format!("TCS Length Mismatch for {tcs} (TCS Schedule vs Cost Estimate)"),
                    format!(
                        "`{tcs}` sums to {pdf_len:.1} m in TCS Schedule PDF vs {xl_len:.1} m in Cost Estimate Lane Configuration."
                    ),
                    None,
                    None,
                    format!("{xl_len:.1} m (Cost Estimate)"),
                    format!("{pdf_len:.1} m (TCS Schedule)"),
                    Some("Schedule-B / TCS / BOQ Reconciliation".into()),
                    "Reconcile TCS stretch lengths between TCS Schedule and BOQ Lane Configuration.",
                    1.0,
                    Provenance::CrossDocumentGraph {
                        check_id: "SCH-X-04".into(),
                    },
                    evs,
                ));
            }
        }
    }
    Ok(())
}

fn check_schedule_c_facilities_sch_x_07(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    let mut stmt = kg.conn().prepare(
        "SELECT DISTINCT value_text FROM design_params WHERE param_name = 'schedule_c_facility'",
    )?;
    let facilities: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if facilities.is_empty() {
        return Ok(());
    }

    let boq_count: i64 = kg
        .conn()
        .query_row("SELECT COUNT(*) FROM boq_items WHERE has_formula_error = 0", [], |r| r.get(0))
        .unwrap_or(0);
    if boq_count == 0 {
        return Ok(());
    }

    for fac in facilities {
        let kw = match fac.as_str() {
            "Toll Plaza" => "%toll%",
            "Highway Lighting" => "%light%",
            "Road Signs & Furniture" => "%sign%",
            "Truck Lay-by / Bus Bay" => "%bus%",
            _ => continue,
        };
        let matched: i64 = kg
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM boq_items WHERE has_formula_error = 0 AND (lower(description) LIKE ?1 OR lower(section) LIKE ?1)",
                rusqlite::params![kw],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if matched == 0 {
            out.push(ReviewObservation::new_machine(
                FocusArea::ScheduleCrossCheck,
                Severity::Major,
                format!("Schedule C Facility `{fac}` Lacks Matched BOQ Line Item"),
                format!("`{fac}` appears in Schedule C (Project Facilities), but no matching line item or sheet was found in the BOQ."),
                None,
                None,
                "0 matched BOQ items",
                format!("Priced BOQ items for {fac}"),
                Some("Schedule-C / BOQ Reconciliation".into()),
                format!("Confirm whether {fac} cost is included under another sub-head or add priced BOQ item."),
                0.9,
                Provenance::CrossDocumentGraph {
                    check_id: "SCH-X-07".into(),
                },
                vec![],
            ));
        }
    }
    Ok(())
}

fn check_chainage_continuity_cmp_chn_01(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    let mut stmt = kg.conn().prepare(
        r#"SELECT cs.doc_id, d.filename, cs.source_role, cs.start_mm, cs.end_mm, cs.tcs_type, cs.page_no, cs.raw_text
           FROM chainage_segments cs
           JOIN documents d ON d.doc_id = cs.doc_id"#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SegRow {
            doc_id: r.get(0)?,
            doc_name: r.get(1)?,
            source_role: r.get(2)?,
            start_mm: r.get(3)?,
            end_mm: r.get(4)?,
            tcs_type: r.get(5)?,
            page_no: r.get(6)?,
            raw_text: r.get(7)?,
        })
    })?;

    let mut by_doc_tcs: BTreeMap<String, Vec<SegRow>> = BTreeMap::new();
    for row in rows {
        let seg = row?;
        if seg.tcs_type.is_some() {
            by_doc_tcs.entry(seg.doc_id.clone()).or_default().push(seg);
        }
    }

    let tol_mm = 1_000_i64; // 1 meter tolerance
    for (_doc_id, mut segs) in by_doc_tcs {
        segs.sort_by_key(|s| (s.start_mm, s.end_mm));
        // Deduplicate exact same intervals
        segs.dedup_by(|a, b| a.start_mm == b.start_mm && a.end_mm == b.end_mm);

        for seg in &segs {
            if seg.start_mm > seg.end_mm {
                let role: DprDocumentRole =
                    serde_json::from_str(&seg.source_role).unwrap_or(DprDocumentRole::Unknown);
                out.push(ReviewObservation::new_machine(
                    FocusArea::CompletenessConsistency,
                    Severity::Critical,
                    "Reversed Chainage Interval in TCS Schedule",
                    format!("Start chainage exceeds end chainage in `{}`.", seg.doc_name),
                    Some(seg.start_mm),
                    Some(seg.end_mm),
                    seg.raw_text.clone(),
                    "start_mm <= end_mm",
                    Some("IRC:SP:84-2019 Section 2".into()),
                    "Correct the reversed chainage bounds in the TCS schedule.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "CMP-CHN-01".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: seg.doc_id.clone(),
                        doc_name: seg.doc_name.clone(),
                        doc_role: role,
                        chapter_or_schedule: Some("TCS Schedule".into()),
                        page_number: seg.page_no,
                        table_or_drawing_ref: None,
                        cell_or_line_ref: None,
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: seg.raw_text.clone(),
                        chainage_mm: Some(seg.start_mm),
                    }],
                ));
            }
        }

        for w in segs.windows(2) {
            let prev = &w[0];
            let next = &w[1];
            let role: DprDocumentRole =
                serde_json::from_str(&next.source_role).unwrap_or(DprDocumentRole::Unknown);

            if next.start_mm > prev.end_mm + tol_mm {
                let gap_m = (next.start_mm - prev.end_mm) as f64 / 1000.0;
                out.push(ReviewObservation::new_machine(
                    FocusArea::CompletenessConsistency,
                    Severity::Major,
                    format!(
                        "Chainage Gap ({gap_m:.1} m) in {}",
                        prev.doc_name
                    ),
                    format!(
                        "Uncovered gap from {} to {} ({gap_m:.1} m) between consecutive TCS rows.",
                        ChainageParser::format_km_plus_m(prev.end_mm),
                        ChainageParser::format_km_plus_m(next.start_mm),
                    ),
                    Some(prev.end_mm),
                    Some(next.start_mm),
                    format!(
                        "{} -> {}",
                        ChainageParser::format_km_plus_m(prev.end_mm),
                        ChainageParser::format_km_plus_m(next.start_mm)
                    ),
                    "Continuous chainage coverage (gap <= 1 m)",
                    Some("Schedule-B / TCS Continuity".into()),
                    "Assign TCS cross-section to the uncovered chainage stretch.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "CMP-CHN-01".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: next.doc_id.clone(),
                        doc_name: next.doc_name.clone(),
                        doc_role: role,
                        chapter_or_schedule: Some("TCS Schedule".into()),
                        page_number: next.page_no,
                        table_or_drawing_ref: None,
                        cell_or_line_ref: None,
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: format!("{} | {}", prev.raw_text, next.raw_text),
                        chainage_mm: Some(prev.end_mm),
                    }],
                ));
            } else if prev.end_mm > next.start_mm + tol_mm {
                let overlap_m = (prev.end_mm - next.start_mm) as f64 / 1000.0;
                out.push(ReviewObservation::new_machine(
                    FocusArea::CompletenessConsistency,
                    Severity::Major,
                    format!("Chainage Overlap ({overlap_m:.1} m) in {}", prev.doc_name),
                    format!(
                        "Overlapping TCS intervals from {} to {} ({overlap_m:.1} m).",
                        ChainageParser::format_km_plus_m(next.start_mm),
                        ChainageParser::format_km_plus_m(prev.end_mm),
                    ),
                    Some(next.start_mm),
                    Some(prev.end_mm),
                    format!("{} overlap", ChainageParser::format_km_plus_m(next.start_mm)),
                    "Mutually exclusive TCS chainages",
                    Some("Schedule-B / TCS Continuity".into()),
                    "Resolve overlapping TCS chainage bounds to prevent double-counted quantities.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "CMP-CHN-01".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: next.doc_id.clone(),
                        doc_name: next.doc_name.clone(),
                        doc_role: role,
                        chapter_or_schedule: Some("TCS Schedule".into()),
                        page_number: next.page_no,
                        table_or_drawing_ref: None,
                        cell_or_line_ref: None,
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: format!("{} | {}", prev.raw_text, next.raw_text),
                        chainage_mm: Some(next.start_mm),
                    }],
                ));
            }
        }
    }
    Ok(())
}

fn check_schedule_d_deviations_sch_x_08(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    let mut stmt = kg.conn().prepare(
        r#"SELECT cs.doc_id, d.filename, cs.start_mm, cs.end_mm, cs.design_speed_kmh, cs.page_no, cs.raw_text
           FROM chainage_segments cs
           JOIN documents d ON d.doc_id = cs.doc_id
           WHERE cs.design_speed_kmh IS NOT NULL AND cs.source_role LIKE '%ScheduleD%'"#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, u32>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;

    let mut sum_m = 0.0_f64;
    let mut last_doc: Option<(String, String, u32)> = None;
    let mut count = 0usize;
    for row in rows {
        let (doc_id, fname, s, e, spd, pno, _raw) = row?;
        sum_m += (e - s) as f64 / 1000.0;
        last_doc = Some((doc_id, fname, pno));
        count += 1;

        if spd < 80.0 {
            out.push(ReviewObservation::new_machine(
                FocusArea::TechnicalValidation,
                Severity::Critical,
                format!("Design Speed Below IRC:SP:84 Absolute Minimum ({spd} km/h)"),
                "Plain/rolling 4-lane highway absolute minimum design speed is 80 km/h.",
                Some(s),
                Some(e),
                format!("{spd} km/h"),
                ">= 80 km/h (Ruling 100 km/h)",
                Some("IRC:SP:84-2019 Clause 2.2".into()),
                "Justify mountainous terrain or realign geometry to achieve >= 80 km/h.",
                1.0,
                Provenance::DeterministicRule {
                    rule_id: "IRC-GEO-001".into(),
                },
                vec![],
            ));
        }
    }

    if count > 0 {
        let declared: Option<(f64, String, u32)> = kg
            .conn()
            .query_row(
                "SELECT value_num, value_text, page_no FROM design_params WHERE param_name = 'schedule_d_deviation_declared_total_m' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        if let (Some((decl_m, decl_txt, decl_p)), Some((doc_id, fname, _))) = (declared, last_doc) {
            if (sum_m - decl_m).abs() > 1.0 {
                out.push(ReviewObservation::new_machine(
                    FocusArea::ScheduleCrossCheck,
                    Severity::Minor,
                    "Schedule D Design Speed Deviation Total Length Arithmetic Mismatch",
                    format!(
                        "Sum of {count} deviation stretches in `{fname}` equals {sum_m:.1} m, whereas declared Total Length states {decl_m:.1} m."
                    ),
                    None,
                    None,
                    format!("{decl_m:.1} m (declared)"),
                    format!("{sum_m:.1} m (computed sum of intervals)"),
                    Some("Schedule-D Annexure-II".into()),
                    "Correct the Total Length figure in Schedule-D Annexure-II.",
                    1.0,
                    Provenance::CrossDocumentGraph {
                        check_id: "SCH-X-08".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id,
                        doc_name: fname,
                        doc_role: DprDocumentRole::ScheduleD,
                        chapter_or_schedule: Some("Annexure-II".into()),
                        page_number: decl_p,
                        table_or_drawing_ref: Some("Deviation in Design Speed".into()),
                        cell_or_line_ref: Some("Total Length Row".into()),
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: decl_txt,
                        chainage_mm: None,
                    }],
                ));
            }
        }
    }
    Ok(())
}

fn check_horizontal_curve_radii_irc_geo_005(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    // Load Schedule D deviation intervals so curves inside declared 80 km/h stretches don't false-alarm as undeclared
    let mut dev_stmt = kg.conn().prepare(
        "SELECT start_mm, end_mm FROM chainage_segments WHERE design_speed_kmh IS NOT NULL AND source_role LIKE '%ScheduleD%'",
    )?;
    let dev_intervals: Vec<(i64, i64)> = dev_stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut stmt = kg.conn().prepare(
        r#"SELECT d.doc_id, d.filename, d.role, dp.value_num, dp.value_text, dp.chainage_mm, dp.page_no
           FROM design_params dp
           JOIN documents d ON d.doc_id = dp.doc_id
           WHERE dp.param_name = 'horizontal_curve_radius_m' AND dp.value_num IS NOT NULL"#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, f64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, u32>(6)?,
        ))
    })?;

    for row in rows {
        let (doc_id, fname, role_json, radius_m, val_txt, ch_mm, page_no) = row?;
        if radius_m >= 400.0 {
            continue;
        }
        let in_sch_d = ch_mm
            .map(|c| dev_intervals.iter().any(|(s, e)| c >= *s && c <= *e))
            .unwrap_or(false);
        if radius_m < 250.0 {
            let role: DprDocumentRole =
                serde_json::from_str(&role_json).unwrap_or(DprDocumentRole::AlignmentData);
            out.push(ReviewObservation::new_machine(
                FocusArea::TechnicalValidation,
                Severity::Critical,
                format!("Horizontal Curve Radius {radius_m:.1} m < 250 m Absolute Minimum"),
                format!("`{fname}` reports horizontal curve `{val_txt}` below IRC:SP:84 absolute minimum 250 m for plain/rolling terrain."),
                ch_mm,
                None,
                format!("{radius_m:.1} m"),
                ">= 250 m abs min (400 m desirable)",
                Some("IRC:SP:84-2019 Clause 2.9".into()),
                "Realign curve radius to >= 250 m (desirable >= 400 m) or document geometric exception.",
                1.0,
                Provenance::DeterministicRule {
                    rule_id: "IRC-GEO-005".into(),
                },
                vec![EvidenceRef {
                    evidence_id: Uuid::new_v4().to_string(),
                    doc_id,
                    doc_name: fname,
                    doc_role: role,
                    chapter_or_schedule: Some("HCR".into()),
                    page_number: page_no,
                    table_or_drawing_ref: Some("HCR".into()),
                    cell_or_line_ref: None,
                    bbox_norm: None,
                    crop_image_path: None,
                    verbatim_excerpt: val_txt,
                    chainage_mm: ch_mm,
                }],
            ));
        } else if !in_sch_d {
            let role: DprDocumentRole =
                serde_json::from_str(&role_json).unwrap_or(DprDocumentRole::AlignmentData);
            out.push(ReviewObservation::new_machine(
                FocusArea::ScheduleCrossCheck,
                Severity::Major,
                format!("Sub-Desirable Curve Radius ({radius_m:.1} m < 400 m) Outside Schedule D"),
                format!("`{fname}` reports `{val_txt}` below 400 m desirable radius and chainage is not covered in Schedule-D Annexure-II speed deviations."),
                ch_mm,
                None,
                format!("{radius_m:.1} m"),
                ">= 400 m desirable (or declared in Schedule D)",
                Some("IRC:SP:84-2019 Clause 2.9 / Schedule D".into()),
                "Increase radius to >= 400 m or record speed/radius deviation in Schedule D.",
                1.0,
                Provenance::CrossDocumentGraph {
                    check_id: "SCH-X-08".into(),
                },
                vec![EvidenceRef {
                    evidence_id: Uuid::new_v4().to_string(),
                    doc_id,
                    doc_name: fname,
                    doc_role: role,
                    chapter_or_schedule: Some("HCR".into()),
                    page_number: page_no,
                    table_or_drawing_ref: Some("HCR".into()),
                    cell_or_line_ref: None,
                    bbox_norm: None,
                    crop_image_path: None,
                    verbatim_excerpt: val_txt,
                    chainage_mm: ch_mm,
                }],
            ));
        }
    }
    Ok(())
}

fn check_structures_and_irc_str(
    kg: &DprKnowledgeGraph,
    out: &mut Vec<ReviewObservation>,
) -> Result<()> {
    struct SRow {
        doc_id: String,
        doc_name: String,
        canonical_key: String,
        role: DprDocumentRole,
        kind: StructureKind,
        label: String,
        center_mm: i64,
        span_config: Option<String>,
        total_len_m: Option<f64>,
        vert_clearance_m: Option<f64>,
        page_no: u32,
    }

    let mut stmt = kg.conn().prepare(
        r#"SELECT s.doc_id, d.filename, s.canonical_key, s.source_role, s.kind, s.struct_label,
                  s.center_mm, s.span_config, s.total_len_m, s.vert_clearance_m, s.page_no
           FROM structures s
           JOIN documents d ON d.doc_id = s.doc_id"#,
    )?;
    let rows = stmt.query_map([], |r| {
        let role: DprDocumentRole =
            serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(DprDocumentRole::Unknown);
        let kind: StructureKind =
            serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(StructureKind::Other);
        Ok(SRow {
            doc_id: r.get(0)?,
            doc_name: r.get(1)?,
            canonical_key: r.get(2)?,
            role,
            kind,
            label: r.get(5)?,
            center_mm: r.get(6)?,
            span_config: r.get(7)?,
            total_len_m: r.get(8)?,
            vert_clearance_m: r.get(9)?,
            page_no: r.get(10)?,
        })
    })?;

    let mut all = Vec::new();
    for r in rows {
        all.push(r?);
    }

    // 1. Mixed ChainageBasis inside Design Chainage tables, Structure Kind checks, Vertical Clearance checks
    for s in &all {
        if s.label.contains("Existing Ch") && matches!(s.role, DprDocumentRole::ScheduleB) {
            out.push(ReviewObservation::new_machine(
                FocusArea::CompletenessConsistency,
                Severity::Major,
                format!("Mixed Existing Chainage in Schedule B Design Table: {}", s.label),
                format!(
                    "`{}` lists `{}` using Existing Chainage inside a Design Chainage structure table.",
                    s.doc_name, s.label
                ),
                Some(s.center_mm),
                None,
                s.label.clone(),
                "Design Chainage (km)",
                Some("Schedule-B Structure Inventory Consistency".into()),
                "Convert and verify the structure's Design Chainage with a Chainage Equation table.",
                1.0,
                Provenance::DeterministicRule {
                    rule_id: "CMP-CHN-01".into(),
                },
                vec![EvidenceRef {
                    evidence_id: Uuid::new_v4().to_string(),
                    doc_id: s.doc_id.clone(),
                    doc_name: s.doc_name.clone(),
                    doc_role: s.role,
                    chapter_or_schedule: Some("Section 7.3".into()),
                    page_number: s.page_no,
                    table_or_drawing_ref: Some("Minor Bridge Table".into()),
                    cell_or_line_ref: None,
                    bbox_norm: None,
                    crop_image_path: None,
                    verbatim_excerpt: s.label.clone(),
                    chainage_mm: Some(s.center_mm),
                }],
            ));
        }

        if s.kind == StructureKind::MinorBridge {
            if let Some(len) = s.total_len_m {
                if len > 60.0 {
                    out.push(ReviewObservation::new_machine(
                        FocusArea::CompletenessConsistency,
                        Severity::Major,
                        format!("Bridge Misclassified as Minor Bridge (Length {len:.1} m > 60 m)"),
                        "Structures with total length > 60 m must be classified as Major Bridges per IRC.",
                        Some(s.center_mm),
                        None,
                        format!("MinorBridge ({len:.1} m)"),
                        "MajorBridge (> 60 m)",
                        Some("IRC:SP:84-2019 Section 7".into()),
                        "Reclassify structure under Major Bridges across Schedule B and GAD inventory.",
                        1.0,
                        Provenance::DeterministicRule {
                            rule_id: "CMP-STR-01".into(),
                        },
                        vec![],
                    ));
                }
            }
        }

        if let Some(clr) = s.vert_clearance_m {
            if s.kind == StructureKind::Vup && clr < 5.5 {
                out.push(ReviewObservation::new_machine(
                    FocusArea::TechnicalValidation,
                    Severity::Critical,
                    format!("VUP Vertical Clearance {clr:.2} m < 5.50 m"),
                    format!("{} at {} specifies vertical clearance {clr:.2} m.", s.label, ChainageParser::format_km_plus_m(s.center_mm)),
                    Some(s.center_mm),
                    None,
                    format!("{clr:.2} m"),
                    ">= 5.50 m",
                    Some("IRC:SP:84-2019 Clause 2.10.2".into()),
                    "Increase VUP vertical clearance to at least 5.50 m.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "IRC-STR-001".into(),
                    },
                    vec![],
                ));
            } else if s.kind == StructureKind::Lvup && clr < 4.0 {
                out.push(ReviewObservation::new_machine(
                    FocusArea::TechnicalValidation,
                    Severity::Major,
                    format!("LVUP Vertical Clearance {clr:.2} m < 4.00 m"),
                    "LVUP minimum vertical clearance is 4.00 m.",
                    Some(s.center_mm),
                    None,
                    format!("{clr:.2} m"),
                    ">= 4.00 m",
                    Some("IRC:SP:84-2019 Clause 2.10.3".into()),
                    "Increase LVUP vertical clearance to >= 4.00 m.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "IRC-STR-002".into(),
                    },
                    vec![],
                ));
            }
        }
    }

    // 2. Schedule B vs DrawingGad cross-check (SCH-X-05)
    let mut by_key: HashMap<String, Vec<&SRow>> = HashMap::new();
    for s in &all {
        by_key.entry(s.canonical_key.clone()).or_default().push(s);
    }
    for (key, group) in by_key {
        let sb = group.iter().find(|s| s.role == DprDocumentRole::ScheduleB);
        let gad = group.iter().find(|s| s.role == DprDocumentRole::DrawingGad);
        if let (Some(sb), Some(gad)) = (sb, gad) {
            if let (Some(sb_span), Some(gad_span)) = (&sb.span_config, &gad.span_config) {
                let norm_sb = sb_span.replace(' ', "").to_ascii_lowercase();
                let norm_gad = gad_span.replace(' ', "").to_ascii_lowercase();
                if norm_sb != norm_gad {
                    out.push(ReviewObservation::new_machine(
                        FocusArea::ScheduleCrossCheck,
                        Severity::Critical,
                        format!("Schedule B vs GAD Span Mismatch ({key})"),
                        format!(
                            "Schedule B specifies `{sb_span}` whereas GAD `{}` specifies `{gad_span}`.",
                            gad.doc_name
                        ),
                        Some(sb.center_mm),
                        None,
                        format!("GAD: {gad_span}"),
                        format!("Schedule B: {sb_span}"),
                        Some("Schedule-B Clause 7.3 / GAD Reconciliation".into()),
                        "Align span arrangement between Schedule B and GAD drawing prior to approval.",
                        1.0,
                        Provenance::CrossDocumentGraph {
                            check_id: "SCH-X-05".into(),
                        },
                        vec![
                            EvidenceRef {
                                evidence_id: Uuid::new_v4().to_string(),
                                doc_id: sb.doc_id.clone(),
                                doc_name: sb.doc_name.clone(),
                                doc_role: sb.role,
                                chapter_or_schedule: Some("Schedule B".into()),
                                page_number: sb.page_no,
                                table_or_drawing_ref: None,
                                cell_or_line_ref: None,
                                bbox_norm: None,
                                crop_image_path: None,
                                verbatim_excerpt: format!("{} | {}", sb.label, sb_span),
                                chainage_mm: Some(sb.center_mm),
                            },
                            EvidenceRef {
                                evidence_id: Uuid::new_v4().to_string(),
                                doc_id: gad.doc_id.clone(),
                                doc_name: gad.doc_name.clone(),
                                doc_role: gad.role,
                                chapter_or_schedule: Some("GAD Drawing".into()),
                                page_number: gad.page_no,
                                table_or_drawing_ref: None,
                                cell_or_line_ref: None,
                                bbox_norm: None,
                                crop_image_path: gad.crop_path_placeholder(),
                                verbatim_excerpt: format!("{} | {}", gad.label, gad_span),
                                chainage_mm: Some(gad.center_mm),
                            },
                        ],
                    ));
                }
            }
        }
    }

    Ok(())
}

trait CropHelper {
    fn crop_path_placeholder(&self) -> Option<String> {
        None
    }
}
impl<T> CropHelper for T {}

fn trigrams(s: &str) -> HashSet<String> {
    let clean: String = s
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace())
        .collect();
    let chars: Vec<char> = clean.chars().collect();
    let mut out = HashSet::new();
    for w in chars.windows(3) {
        out.insert(w.iter().collect());
    }
    out
}

fn trigram_jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = (a.len() + b.len()) as f64 - inter;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn check_boq_cmp_boq_01(kg: &DprKnowledgeGraph, out: &mut Vec<ReviewObservation>) -> Result<()> {
    let mut stmt = kg.conn().prepare(
        r#"SELECT b.doc_id, d.filename, d.role, b.sheet_name, b.item_no, b.morth_clause, b.description,
                  b.unit, b.qty, b.rate_inr, b.amount_inr, b.computed_amount_inr, b.page_no, b.has_formula_error, b.raw_error
           FROM boq_items b
           JOIN documents d ON d.doc_id = b.doc_id"#,
    )?;

    struct BoqRow {
        doc_id: String,
        filename: String,
        role: DprDocumentRole,
        sheet: String,
        item_no: String,
        morth: Option<String>,
        desc: String,
        unit: String,
        qty: Option<f64>,
        rate: Option<f64>,
        amount: Option<f64>,
        computed: Option<f64>,
        page_no: u32,
        has_err: bool,
        raw_err: Option<String>,
    }

    let rows = stmt.query_map([], |r| {
        let role: DprDocumentRole =
            serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(DprDocumentRole::BoqCostEstimate);
        Ok(BoqRow {
            doc_id: r.get(0)?,
            filename: r.get(1)?,
            role,
            sheet: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            item_no: r.get(4)?,
            morth: r.get(5)?,
            desc: r.get(6)?,
            unit: r.get(7)?,
            qty: r.get(8)?,
            rate: r.get(9)?,
            amount: r.get(10)?,
            computed: r.get(11)?,
            page_no: r.get(12)?,
            has_err: r.get::<_, i32>(13)? != 0,
            raw_err: r.get(14)?,
        })
    })?;

    let mut all = Vec::new();
    for r in rows {
        all.push(r?);
    }

    // Group spreadsheet formula errors by (doc_id, filename, sheet, error_type) so appraisal reports stay crisp
    let mut err_groups: BTreeMap<(String, String, DprDocumentRole, String, u32, String), Vec<String>> =
        BTreeMap::new();
    for r in &all {
        if r.has_err {
            let err_txt = r.raw_err.clone().unwrap_or_else(|| "Error".into());
            err_groups
                .entry((
                    r.doc_id.clone(),
                    r.filename.clone(),
                    r.role,
                    r.sheet.clone(),
                    r.page_no,
                    err_txt,
                ))
                .or_default()
                .push(r.item_no.clone());
            continue;
        }

        if let (Some(amt), Some(comp)) = (r.amount, r.computed) {
            let diff = (amt - comp).abs();
            // Ignore minor floating-point rounding <= 5 INR unless substantial
            if diff > 5.0 {
                let sev = if diff > 10_000.0 {
                    Severity::Major
                } else {
                    Severity::Minor
                };
                out.push(ReviewObservation::new_machine(
                    FocusArea::CompletenessConsistency,
                    sev,
                    format!("BOQ Arithmetic Mismatch in `{}` [{}]", r.filename, r.sheet),
                    format!(
                        "Item `{}` ({}) reports amount Rs. {amt:.2} vs qty ({:.2}) × rate ({:.2}) = Rs. {comp:.2} (diff Rs. {diff:.2}).",
                        r.item_no,
                        r.desc.chars().take(60).collect::<String>(),
                        r.qty.unwrap_or(0.0),
                        r.rate.unwrap_or(0.0)
                    ),
                    None,
                    None,
                    format!("Rs. {amt:.2}"),
                    format!("Rs. {comp:.2}"),
                    Some("BOQ Arithmetic Verification".into()),
                    "Recompute line item amount and cascade updated totals to Recap sheet.",
                    1.0,
                    Provenance::DeterministicRule {
                        rule_id: "CMP-BOQ-01".into(),
                    },
                    vec![EvidenceRef {
                        evidence_id: Uuid::new_v4().to_string(),
                        doc_id: r.doc_id.clone(),
                        doc_name: r.filename.clone(),
                        doc_role: r.role,
                        chapter_or_schedule: Some(r.sheet.clone()),
                        page_number: r.page_no,
                        table_or_drawing_ref: Some(r.sheet.clone()),
                        cell_or_line_ref: Some(format!("Item {}", r.item_no)),
                        bbox_norm: None,
                        crop_image_path: None,
                        verbatim_excerpt: r.desc.chars().take(180).collect(),
                        chainage_mm: None,
                    }],
                ));
            }
        }
    }

    for ((doc_id, filename, role, sheet, page_no, err_txt), cells) in err_groups {
        let count = cells.len();
        let samples = cells.into_iter().take(5).collect::<Vec<_>>().join(", ");
        out.push(ReviewObservation::new_machine(
            FocusArea::CompletenessConsistency,
            Severity::Major,
            format!("Spreadsheet Formula Error ({err_txt} × {count}) in `{filename}` [{sheet}]"),
            format!(
                "{count} cell(s) in sheet `{sheet}` of `{filename}` evaluate to Excel error `{err_txt}` (samples: {samples})."
            ),
            None,
            None,
            format!("{err_txt} ({count} cells)"),
            "Valid numeric formula evaluation",
            Some("BOQ & Engineering Spreadsheet Integrity".into()),
            format!("Fix broken formula references in sheet `{sheet}` (starting at {samples})."),
            1.0,
            Provenance::DeterministicRule {
                rule_id: "CMP-BOQ-01".into(),
            },
            vec![EvidenceRef {
                evidence_id: Uuid::new_v4().to_string(),
                doc_id,
                doc_name: filename,
                doc_role: role,
                chapter_or_schedule: Some(sheet.clone()),
                page_number: page_no,
                table_or_drawing_ref: Some(sheet),
                cell_or_line_ref: Some(samples.clone()),
                bbox_norm: None,
                crop_image_path: None,
                verbatim_excerpt: format!("{err_txt} across {count} cell(s): {samples}"),
                chainage_mm: None,
            }],
        ));
    }

    // Duplicate BOQ line detection within same sheet/clause with >= 0.90 trigram Jaccard
    let mut by_sheet: HashMap<(&str, &str), Vec<&BoqRow>> = HashMap::new();
    for r in &all {
        if !r.has_err && r.desc.len() >= 20 {
            by_sheet
                .entry((r.doc_id.as_str(), r.sheet.as_str()))
                .or_default()
                .push(r);
        }
    }
    for ((_doc, sheet), items) in by_sheet {
        if items.len() > 250 {
            continue;
        }
        let tgs: Vec<HashSet<String>> = items.iter().map(|i| trigrams(&i.desc)).collect();
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                if items[i].unit.eq_ignore_ascii_case(&items[j].unit)
                    && items[i].morth == items[j].morth
                    && trigram_jaccard(&tgs[i], &tgs[j]) >= 0.90
                {
                    out.push(ReviewObservation::new_machine(
                        FocusArea::CompletenessConsistency,
                        Severity::Major,
                        format!("Potential Duplicate BOQ Item in `{sheet}`"),
                        format!(
                            "Items `{}` and `{}` share identical unit/clause and >=90% description overlap.",
                            items[i].item_no, items[j].item_no
                        ),
                        None,
                        None,
                        format!("{} & {}", items[i].item_no, items[j].item_no),
                        "Unique non-duplicated BOQ line items",
                        Some("MoRTH BOQ Deduplication".into()),
                        "Verify whether the second line item is duplicated or applies to a distinct sub-head.",
                        0.92,
                        Provenance::DeterministicRule {
                            rule_id: "CMP-BOQ-01".into(),
                        },
                        vec![],
                    ));
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpr_core::{ChainageBasis, HighwaySide, SourceFormat, StructureResolver};
    use dpr_kg::{
        BoqItemRecord, ChainageSegmentRecord, DesignParamRecord, DocumentRecord, StructureRecord,
    };

    fn seed_clean_kg() -> DprKnowledgeGraph {
        let kg = DprKnowledgeGraph::open_in_memory().unwrap();
        let roles = [
            ("d1", "MainReport.pdf", DprDocumentRole::MainReportVol1, SourceFormat::PdfDigital),
            ("d2", "Design.pdf", DprDocumentRole::DesignReportVol2, SourceFormat::PdfDigital),
            ("d3", "SchA.pdf", DprDocumentRole::ScheduleA, SourceFormat::PdfDigital),
            ("d4", "SchB.pdf", DprDocumentRole::ScheduleB, SourceFormat::PdfDigital),
            ("d5", "SchC.pdf", DprDocumentRole::ScheduleC, SourceFormat::PdfDigital),
            ("d6", "SchD.pdf", DprDocumentRole::ScheduleD, SourceFormat::PdfDigital),
            ("d7", "TCS.pdf", DprDocumentRole::DrawingTcs, SourceFormat::PdfDigital),
            ("d8", "PP.pdf", DprDocumentRole::DrawingPlanProfile, SourceFormat::PdfDigital),
            ("d9", "BOQ.xlsx", DprDocumentRole::BoqCostEstimate, SourceFormat::Xlsx),
            ("d10", "GAD.pdf", DprDocumentRole::DrawingGad, SourceFormat::PdfDigital),
            ("d11", "ESIA.pdf", DprDocumentRole::EsiaClearance, SourceFormat::PdfDigital),
        ];
        for (id, name, role, fmt) in roles {
            kg.insert_document(&DocumentRecord {
                doc_id: id.into(),
                filename: name.into(),
                sha256: "abc".into(),
                role,
                source_format: fmt,
                page_count: 10,
                is_scanned: false,
            })
            .unwrap();
        }
        kg.insert_chainage_segment(&ChainageSegmentRecord {
            doc_id: "d7".into(),
            source_role: DprDocumentRole::DrawingTcs,
            basis: ChainageBasis::Design,
            start_mm: 100_000_000,
            end_mm: 110_000_000,
            lane_config: Some("4-Lane".into()),
            tcs_type: Some("TCS-1".into()),
            side: HighwaySide::Both,
            terrain: None,
            design_speed_kmh: None,
            carriageway_w_m: None,
            paved_shoulder_w_m: None,
            median_w_m: None,
            row_w_m: None,
            page_no: 1,
            raw_text: "1 100+000 110+000 10000 TCS-1".into(),
        })
        .unwrap();
        kg
    }

    #[test]
    fn zero_false_positives_on_clean_synthetic_dpr() {
        let kg = seed_clean_kg();
        let obs = run_all_deterministic_checks(&kg).unwrap();
        assert_eq!(obs.len(), 0, "unexpected observations: {obs:?}");
    }

    #[test]
    fn fault_injection_catches_all_five_fault_classes() {
        let kg = seed_clean_kg();

        // 1. Chainage gap (110+000 -> 110+500)
        kg.insert_chainage_segment(&ChainageSegmentRecord {
            doc_id: "d7".into(),
            source_role: DprDocumentRole::DrawingTcs,
            basis: ChainageBasis::Design,
            start_mm: 110_500_000,
            end_mm: 112_000_000,
            lane_config: Some("4-Lane".into()),
            tcs_type: Some("TCS-2".into()),
            side: HighwaySide::Both,
            terrain: None,
            design_speed_kmh: None,
            carriageway_w_m: None,
            paved_shoulder_w_m: None,
            median_w_m: None,
            row_w_m: None,
            page_no: 1,
            raw_text: "2 110+500 112+000 1500 TCS-2".into(),
        })
        .unwrap();

        // 2. VUP clearance 4.9 m (< 5.5 m) + 3. Sch B (3x25m) vs GAD (2x30m)
        let key = StructureResolver::canonical_key(StructureKind::Vup, 105_000_000);
        kg.insert_structure(&StructureRecord {
            struct_id: "s-sb".into(),
            doc_id: "d4".into(),
            canonical_key: key.clone(),
            source_role: DprDocumentRole::ScheduleB,
            kind: StructureKind::Vup,
            struct_label: "VUP-1".into(),
            center_mm: 105_000_000,
            start_mm: None,
            end_mm: None,
            span_config: Some("3 x 25".into()),
            num_spans: Some(3),
            total_len_m: Some(75.0),
            deck_width_m: None,
            vert_clearance_m: Some(4.9),
            hfl_m: None,
            frl_m: None,
            skew_deg: None,
            page_no: 11,
            drawing_no: None,
            bbox_json: None,
            crop_path: None,
        })
        .unwrap();
        kg.insert_structure(&StructureRecord {
            struct_id: "s-gad".into(),
            doc_id: "d10".into(),
            canonical_key: key,
            source_role: DprDocumentRole::DrawingGad,
            kind: StructureKind::Vup,
            struct_label: "GAD-VUP-1".into(),
            center_mm: 105_000_000,
            start_mm: None,
            end_mm: None,
            span_config: Some("2 x 30".into()),
            num_spans: Some(2),
            total_len_m: Some(60.0),
            deck_width_m: None,
            vert_clearance_m: Some(5.5),
            hfl_m: None,
            frl_m: None,
            skew_deg: None,
            page_no: 1,
            drawing_no: Some("GAD-1".into()),
            bbox_json: None,
            crop_path: None,
        })
        .unwrap();

        // 4. BOQ arithmetic mismatch + formula error
        kg.insert_boq_item(&BoqItemRecord {
            doc_id: "d9".into(),
            sheet_name: Some("Abs-MCW".into()),
            item_no: "1".into(),
            morth_clause: Some("305".into()),
            description: "Construction of subgrade with approved material from borrow pits".into(),
            unit: "Cum".into(),
            qty: Some(100.0),
            rate_inr: Some(200.0),
            amount_inr: Some(50000.0),
            computed_amount_inr: Some(20000.0),
            section: "Abs-MCW".into(),
            page_no: 1,
            has_formula_error: false,
            raw_error: None,
        })
        .unwrap();
        kg.insert_boq_item(&BoqItemRecord {
            doc_id: "d9".into(),
            sheet_name: Some("Abs-Toll".into()),
            item_no: "R1C1".into(),
            morth_clause: None,
            description: "Excel formula error".into(),
            unit: String::new(),
            qty: None,
            rate_inr: None,
            amount_inr: None,
            computed_amount_inr: None,
            section: "Abs-Toll".into(),
            page_no: 2,
            has_formula_error: true,
            raw_error: Some("Ref".into()),
        })
        .unwrap();

        // 5. Superseded IRC:21-2000 citation
        kg.insert_design_param(&DesignParamRecord {
            doc_id: "d2".into(),
            source_role: DprDocumentRole::DesignReportVol2,
            param_name: "cited_standard".into(),
            value_num: None,
            value_text: "IRC:21-2000".into(),
            unit: None,
            chainage_mm: None,
            code_ref_cited: Some("IRC:21-2000".into()),
            page_no: 42,
        })
        .unwrap();

        let obs = run_all_deterministic_checks(&kg).unwrap();
        let titles: Vec<&str> = obs.iter().map(|o| o.title.as_str()).collect();
        assert!(titles.iter().any(|t| t.contains("Chainage Gap")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("VUP Vertical Clearance")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("Schedule B vs GAD Span Mismatch")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("BOQ Arithmetic Mismatch")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("Spreadsheet Formula Error")), "{titles:?}");
        assert!(titles.iter().any(|t| t.contains("Superseded Standard Cited")), "{titles:?}");
    }
}
