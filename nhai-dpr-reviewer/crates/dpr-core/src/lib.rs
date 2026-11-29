use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid chainage string: {0}")]
    InvalidChainage(String),
    #[error("invalid chainage interval: start {start_mm} > end {end_mm}")]
    ReversedInterval { start_mm: i64, end_mm: i64 },
    #[error("unrecognized unit: {0}")]
    UnknownUnit(String),
    #[error("HITL transition rejected: {0}")]
    InvalidHitlTransition(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DprDocumentRole {
    MainReportVol1,
    DesignReportVol2,
    ScheduleA,
    ScheduleB,
    ScheduleC,
    ScheduleD,
    DrawingGad,
    DrawingTcs,
    DrawingPlanProfile,
    DrawingRoadFurniture,
    BoqCostEstimate,
    AlignmentData,
    EsiaClearance,
    SurveyInvestigation,
    PresentationPatsc,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceFormat {
    PdfDigital,
    PdfScanned,
    PdfHybrid,
    Xlsx,
    Csv,
    Pptx,
    Kmz,
    RasterImage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChainageBasis {
    Design,
    Existing,
    Unspecified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HighwaySide {
    Lhs,
    Rhs,
    Both,
    Median,
    Centerline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainageInterval {
    pub start_mm: i64,
    pub end_mm: i64,
    pub side: HighwaySide,
    pub basis: ChainageBasis,
}

impl ChainageInterval {
    pub fn new(
        start_mm: i64,
        end_mm: i64,
        side: HighwaySide,
        basis: ChainageBasis,
    ) -> Result<Self, CoreError> {
        if start_mm > end_mm {
            return Err(CoreError::ReversedInterval { start_mm, end_mm });
        }
        Ok(Self {
            start_mm,
            end_mm,
            side,
            basis,
        })
    }

    pub fn length_mm(&self) -> i64 {
        self.end_mm - self.start_mm
    }
}

pub struct ChainageParser;

impl ChainageParser {
    /// Parses Indian highway chainage strings into integer millimeters.
    /// Supports: "Km 12+450", "KM. 012+450.50", "116+670.00m", "118/745", "Ch: 12.450".
    pub fn parse_mm(raw: &str) -> Result<i64, CoreError> {
        static PLUS_SLASH_RE: OnceLock<Regex> = OnceLock::new();
        static DECIMAL_KM_RE: OnceLock<Regex> = OnceLock::new();

        let s = raw.trim();
        let plus_slash = PLUS_SLASH_RE.get_or_init(|| {
            Regex::new(r"(?i)(?:km\.?|ch\.?:?|design\s*ch\.?|existing\s*ch\.?)?\s*(\d{1,4})\s*[+/]\s*(\d{1,3}(?:\.\d+)?)\s*m?\b").unwrap()
        });
        if let Some(caps) = plus_slash.captures(s) {
            let km: i64 = caps[1]
                .parse()
                .map_err(|_| CoreError::InvalidChainage(raw.to_string()))?;
            let m: f64 = caps[2]
                .parse()
                .map_err(|_| CoreError::InvalidChainage(raw.to_string()))?;
            if m >= 1000.0 || m < 0.0 {
                return Err(CoreError::InvalidChainage(raw.to_string()));
            }
            let total_mm = km * 1_000_000 + (m * 1_000.0).round() as i64;
            return Ok(total_mm);
        }

        let dec_km = DECIMAL_KM_RE.get_or_init(|| {
            Regex::new(r"(?i)(?:km\.?|ch\.?:?)?\s*(\d{1,4}\.\d{1,4})\s*(?:km)?\b").unwrap()
        });
        if let Some(caps) = dec_km.captures(s) {
            let km: f64 = caps[1]
                .parse()
                .map_err(|_| CoreError::InvalidChainage(raw.to_string()))?;
            return Ok((km * 1_000_000.0).round() as i64);
        }

        Err(CoreError::InvalidChainage(raw.to_string()))
    }

    pub fn format_km_plus_m(chainage_mm: i64) -> String {
        let sign = if chainage_mm < 0 { "-" } else { "" };
        let abs = chainage_mm.abs();
        let km = abs / 1_000_000;
        let rem_mm = abs % 1_000_000;
        let m = rem_mm / 1_000;
        let sub_mm = rem_mm % 1_000;
        if sub_mm == 0 {
            format!("{sign}{km}+{m:03}")
        } else {
            format!("{sign}{km}+{m:03}.{sub_mm:03}")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CanonicalUnit {
    LengthMm(i64),
    AreaSqm(f64),
    VolumeCum(f64),
    Count(f64),
    MassKg(f64),
    CurrencyInr(f64),
}

pub struct UnitNormalizer;

impl UnitNormalizer {
    pub fn normalize_unit_label(raw: &str) -> Result<&'static str, CoreError> {
        let s = raw.trim().to_ascii_lowercase().replace('.', "");
        match s.as_str() {
            "m" | "mtr" | "mtrs" | "rm" | "rmt" | "meter" | "meters" => Ok("m"),
            "km" | "kms" | "kilometer" | "kilometers" => Ok("km"),
            "mm" => Ok("mm"),
            "sqm" | "sq m" | "m2" | "sqmt" => Ok("sqm"),
            "cum" | "cu m" | "m3" | "cumt" => Ok("cum"),
            "no" | "nos" | "each" | "ea" | "unit" | "set" => Ok("nos"),
            "kg" | "kgs" => Ok("kg"),
            "mt" | "tonne" | "tonnes" | "t" => Ok("mt"),
            "ls" | "lump sum" | "lumpsum" => Ok("ls"),
            _ => Err(CoreError::UnknownUnit(raw.to_string())),
        }
    }

    pub fn to_inr(value: f64, scale_hint: &str) -> f64 {
        let s = scale_hint.trim().to_ascii_lowercase();
        if s.contains("cr") {
            value * 10_000_000.0
        } else if s.contains("lac") || s.contains("lakh") {
            value * 100_000.0
        } else {
            value
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StructureKind {
    MajorBridge,
    MinorBridge,
    CulvertBox,
    CulvertPipe,
    CulvertSlab,
    Vup,
    Vop,
    Lvup,
    Svup,
    Pup,
    Cup,
    Flyover,
    Rob,
    Rub,
    Overpass,
    Interchange,
    TollPlaza,
    Other,
}

pub struct StructureResolver;

impl StructureResolver {
    pub fn classify_label(label: &str, total_len_m: Option<f64>) -> StructureKind {
        let u = label.to_ascii_uppercase();
        if u.contains("VOP") || u.contains("VEHICLE OVERPASS") {
            StructureKind::Vop
        } else if u.contains("LVUP") || u.contains("LIGHT VEHICLE UNDERPASS") {
            StructureKind::Lvup
        } else if u.contains("SVUP") || u.contains("SMALL VEHICLE UNDERPASS") {
            StructureKind::Svup
        } else if u.contains("VUP") || u.contains("VEHICULAR UNDERPASS") {
            StructureKind::Vup
        } else if u.contains("PUP") || u.contains("PEDESTRIAN UNDERPASS") {
            StructureKind::Pup
        } else if u.contains("CUP") || u.contains("CATTLE UNDERPASS") {
            StructureKind::Cup
        } else if u.contains("FLYOVER") {
            StructureKind::Flyover
        } else if u.contains("ROB") || u.contains("ROAD OVER BRIDGE") {
            StructureKind::Rob
        } else if u.contains("RUB") || u.contains("ROAD UNDER BRIDGE") {
            StructureKind::Rub
        } else if u.contains("INTERCHANGE") {
            StructureKind::Interchange
        } else if u.contains("TOLL PLAZA") {
            StructureKind::TollPlaza
        } else if u.contains("PIPE CULVERT") || u.contains("HPC") {
            StructureKind::CulvertPipe
        } else if u.contains("BOX CULVERT") {
            StructureKind::CulvertBox
        } else if u.contains("SLAB CULVERT") {
            StructureKind::CulvertSlab
        } else if u.contains("MJB") || u.contains("MAJOR BRIDGE") {
            StructureKind::MajorBridge
        } else if u.contains("MNB") || u.contains("MINOR BRIDGE") {
            if let Some(len) = total_len_m {
                if len > 60.0 {
                    return StructureKind::MajorBridge;
                }
            }
            StructureKind::MinorBridge
        } else if u.contains("CULVERT") {
            StructureKind::CulvertBox
        } else if let Some(len) = total_len_m {
            if len > 60.0 {
                StructureKind::MajorBridge
            } else if len > 6.0 {
                StructureKind::MinorBridge
            } else {
                StructureKind::CulvertBox
            }
        } else {
            StructureKind::Other
        }
    }

    pub fn canonical_key(kind: StructureKind, chainage_mm: i64) -> String {
        // Bucket to nearest 50m (50_000 mm) for cross-document reconciliation
        let bucket = (chainage_mm + 25_000) / 50_000 * 50_000;
        format!("{kind:?}@{}", ChainageParser::format_km_plus_m(bucket))
    }

    pub fn parse_span_arrangement(raw: &str) -> Option<(u32, f64, f64)> {
        static SPAN_RE: OnceLock<Regex> = OnceLock::new();
        let re = SPAN_RE.get_or_init(|| {
            Regex::new(r"(?i)(\d+)\s*[xX×]\s*(\d+(?:\.\d+)?)\s*m?").unwrap()
        });
        let caps = re.captures(raw)?;
        let count: u32 = caps[1].parse().ok()?;
        let span_m: f64 = caps[2].parse().ok()?;
        Some((count, span_m, count as f64 * span_m))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FocusArea {
    ExtractionGap,
    TechnicalValidation,
    ScheduleCrossCheck,
    CompletenessConsistency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Severity {
    Advisory,
    Minor,
    Major,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HitlStatus {
    Pending,
    Confirmed,
    SeverityEdited,
    Deferred,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Provenance {
    DeterministicRule { rule_id: String },
    CrossDocumentGraph { check_id: String },
    RagLlmVerified {
        citation_verified: bool,
        cited_clause_ids: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRef {
    pub evidence_id: String,
    pub doc_id: String,
    pub doc_name: String,
    pub doc_role: DprDocumentRole,
    pub chapter_or_schedule: Option<String>,
    pub page_number: u32,
    pub table_or_drawing_ref: Option<String>,
    pub cell_or_line_ref: Option<String>,
    pub bbox_norm: Option<[f32; 4]>,
    pub crop_image_path: Option<String>,
    pub verbatim_excerpt: String,
    pub chainage_mm: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewObservation {
    pub observation_id: String,
    pub focus_area: FocusArea,
    pub severity: Severity,
    pub original_severity: Severity,
    pub title: String,
    pub description: String,
    pub chainage_start_mm: Option<i64>,
    pub chainage_end_mm: Option<i64>,
    pub extracted_value: String,
    pub expected_value_or_rule: String,
    pub normative_code_clause: Option<String>,
    pub suggested_action: String,
    pub confidence: f32,
    pub provenance: Provenance,
    pub evidence: Vec<EvidenceRef>,
    pub hitl_status: HitlStatus,
    pub machine_generated: bool,
    pub created_at: DateTime<Utc>,
}

impl ReviewObservation {
    #[allow(clippy::too_many_arguments)]
    pub fn new_machine(
        focus_area: FocusArea,
        severity: Severity,
        title: impl Into<String>,
        description: impl Into<String>,
        chainage_start_mm: Option<i64>,
        chainage_end_mm: Option<i64>,
        extracted_value: impl Into<String>,
        expected_value_or_rule: impl Into<String>,
        normative_code_clause: Option<String>,
        suggested_action: impl Into<String>,
        confidence: f32,
        provenance: Provenance,
        evidence: Vec<EvidenceRef>,
    ) -> Self {
        Self {
            observation_id: Uuid::new_v4().to_string(),
            focus_area,
            severity,
            original_severity: severity,
            title: title.into(),
            description: description.into(),
            chainage_start_mm,
            chainage_end_mm,
            extracted_value: extracted_value.into(),
            expected_value_or_rule: expected_value_or_rule.into(),
            normative_code_clause,
            suggested_action: suggested_action.into(),
            confidence: confidence.clamp(0.0, 1.0),
            provenance,
            evidence,
            hitl_status: HitlStatus::Pending,
            machine_generated: true,
            created_at: Utc::now(),
        }
    }

    pub fn validate_transition(
        &self,
        new_status: HitlStatus,
        comment: &str,
        reviewer_name: &str,
    ) -> Result<(), CoreError> {
        if reviewer_name.trim().is_empty() {
            return Err(CoreError::InvalidHitlTransition(
                "reviewer_name cannot be empty".into(),
            ));
        }
        let needs_rationale = matches!(
            new_status,
            HitlStatus::SeverityEdited | HitlStatus::Dismissed | HitlStatus::Deferred | HitlStatus::Pending
        );
        if needs_rationale && comment.trim().chars().count() < 10 {
            return Err(CoreError::InvalidHitlTransition(
                "rationale comment must be at least 10 characters".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_indian_chainage_formats() {
        assert_eq!(ChainageParser::parse_mm("Km 12+450").unwrap(), 12_450_000);
        assert_eq!(ChainageParser::parse_mm("Design Ch. 116+670").unwrap(), 116_670_000);
        assert_eq!(ChainageParser::parse_mm("118/745").unwrap(), 118_745_000);
        assert_eq!(ChainageParser::parse_mm("117+089.59m").unwrap(), 117_089_590);
        assert_eq!(ChainageParser::parse_mm("Ch: 12.450").unwrap(), 12_450_000);
        assert_eq!(ChainageParser::format_km_plus_m(116_670_000), "116+670");
    }

    #[test]
    fn parses_spans_and_structures() {
        assert_eq!(
            StructureResolver::parse_span_arrangement("3 x 30.0 m"),
            Some((3, 30.0, 90.0))
        );
        assert_eq!(
            StructureResolver::classify_label("Minor Bridge", Some(75.0)),
            StructureKind::MajorBridge
        );
        assert_eq!(
            StructureResolver::classify_label("2.9.3 Light Vehicle Underpasses (LVUP)", None),
            StructureKind::Lvup
        );
    }

    #[test]
    fn enforces_hitl_rationale_guard() {
        let obs = ReviewObservation::new_machine(
            FocusArea::TechnicalValidation,
            Severity::Critical,
            "VUP clearance below 5.5m",
            "Measured 4.9m vs 5.5m",
            Some(120_000_000),
            None,
            "4.9 m",
            ">= 5.5 m",
            Some("IRC:SP:84-2019 Clause 2.10.2".into()),
            "Revise vertical profile",
            1.0,
            Provenance::DeterministicRule {
                rule_id: "IRC-STR-001".into(),
            },
            vec![],
        );
        assert!(obs.machine_generated);
        assert!(obs.validate_transition(HitlStatus::Confirmed, "", "Officer A").is_ok());
        assert!(obs.validate_transition(HitlStatus::Dismissed, "short", "Officer A").is_err());
        assert!(obs
            .validate_transition(HitlStatus::Dismissed, "Approved by RO circular", "Officer A")
            .is_ok());
    }
}
