use anyhow::{Context, Result};
use dpr_core::{
    ChainageBasis, DprDocumentRole, HighwaySide, HitlStatus, ReviewObservation, Severity,
    SourceFormat, StructureKind,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRecord {
    pub doc_id: String,
    pub filename: String,
    pub sha256: String,
    pub role: DprDocumentRole,
    pub source_format: SourceFormat,
    pub page_count: u32,
    pub is_scanned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageRecord {
    pub doc_id: String,
    pub page_no: u32,
    pub ocr_used: bool,
    pub mean_ocr_conf: f32,
    pub text_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainageSegmentRecord {
    pub doc_id: String,
    pub source_role: DprDocumentRole,
    pub basis: ChainageBasis,
    pub start_mm: i64,
    pub end_mm: i64,
    pub lane_config: Option<String>,
    pub tcs_type: Option<String>,
    pub side: HighwaySide,
    pub terrain: Option<String>,
    pub design_speed_kmh: Option<f64>,
    pub carriageway_w_m: Option<f64>,
    pub paved_shoulder_w_m: Option<f64>,
    pub median_w_m: Option<f64>,
    pub row_w_m: Option<f64>,
    pub page_no: u32,
    pub raw_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructureRecord {
    pub struct_id: String,
    pub doc_id: String,
    pub canonical_key: String,
    pub source_role: DprDocumentRole,
    pub kind: StructureKind,
    pub struct_label: String,
    pub center_mm: i64,
    pub start_mm: Option<i64>,
    pub end_mm: Option<i64>,
    pub span_config: Option<String>,
    pub num_spans: Option<u32>,
    pub total_len_m: Option<f64>,
    pub deck_width_m: Option<f64>,
    pub vert_clearance_m: Option<f64>,
    pub hfl_m: Option<f64>,
    pub frl_m: Option<f64>,
    pub skew_deg: Option<f64>,
    pub page_no: u32,
    pub drawing_no: Option<String>,
    pub bbox_json: Option<String>,
    pub crop_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoqItemRecord {
    pub doc_id: String,
    pub sheet_name: Option<String>,
    pub item_no: String,
    pub morth_clause: Option<String>,
    pub description: String,
    pub unit: String,
    pub qty: Option<f64>,
    pub rate_inr: Option<f64>,
    pub amount_inr: Option<f64>,
    pub computed_amount_inr: Option<f64>,
    pub section: String,
    pub page_no: u32,
    pub has_formula_error: bool,
    pub raw_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesignParamRecord {
    pub doc_id: String,
    pub source_role: DprDocumentRole,
    pub param_name: String,
    pub value_num: Option<f64>,
    pub value_text: String,
    pub unit: Option<String>,
    pub chainage_mm: Option<i64>,
    pub code_ref_cited: Option<String>,
    pub page_no: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormativeClause {
    pub clause_id: String,
    pub code_name: String,
    pub edition_year: i32,
    pub is_superseded: bool,
    pub superseded_by: Option<String>,
    pub clause_no: String,
    pub title: String,
    pub full_text: String,
    pub effective_date: Option<String>,
}

pub struct DprKnowledgeGraph {
    conn: Connection,
}

impl DprKnowledgeGraph {
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let kg = Self { conn };
        kg.init_schema()?;
        Ok(kg)
    }

    pub fn open_file(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open SQLite DB at {}", path.display()))?;
        let kg = Self { conn };
        kg.init_schema()?;
        Ok(kg)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS documents (
                doc_id TEXT PRIMARY KEY,
                filename TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                role TEXT NOT NULL,
                source_format TEXT NOT NULL,
                page_count INTEGER NOT NULL,
                is_scanned INTEGER NOT NULL,
                ingested_at TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TABLE IF NOT EXISTS pages (
                page_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                page_no INTEGER NOT NULL,
                ocr_used INTEGER NOT NULL,
                mean_ocr_conf REAL NOT NULL,
                text_content TEXT NOT NULL,
                UNIQUE(doc_id, page_no)
            );

            CREATE TABLE IF NOT EXISTS extracted_tables (
                table_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                page_no INTEGER NOT NULL,
                caption TEXT,
                header_json TEXT NOT NULL,
                rows_json TEXT NOT NULL,
                conf REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chainage_segments (
                seg_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                source_role TEXT NOT NULL,
                basis TEXT NOT NULL,
                start_mm INTEGER NOT NULL,
                end_mm INTEGER NOT NULL,
                lane_config TEXT,
                tcs_type TEXT,
                side TEXT NOT NULL,
                terrain TEXT,
                design_speed_kmh REAL,
                carriageway_w_m REAL,
                paved_shoulder_w_m REAL,
                median_w_m REAL,
                row_w_m REAL,
                page_no INTEGER NOT NULL,
                raw_text TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS structures (
                struct_id TEXT PRIMARY KEY,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                canonical_key TEXT NOT NULL,
                source_role TEXT NOT NULL,
                kind TEXT NOT NULL,
                struct_label TEXT NOT NULL,
                center_mm INTEGER NOT NULL,
                start_mm INTEGER,
                end_mm INTEGER,
                span_config TEXT,
                num_spans INTEGER,
                total_len_m REAL,
                deck_width_m REAL,
                vert_clearance_m REAL,
                hfl_m REAL,
                frl_m REAL,
                skew_deg REAL,
                page_no INTEGER NOT NULL,
                drawing_no TEXT,
                bbox_json TEXT,
                crop_path TEXT
            );

            CREATE TABLE IF NOT EXISTS boq_items (
                boq_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                sheet_name TEXT,
                item_no TEXT NOT NULL,
                morth_clause TEXT,
                description TEXT NOT NULL,
                unit TEXT NOT NULL,
                qty REAL,
                rate_inr REAL,
                amount_inr REAL,
                computed_amount_inr REAL,
                section TEXT NOT NULL,
                page_no INTEGER NOT NULL,
                has_formula_error INTEGER NOT NULL DEFAULT 0,
                raw_error TEXT
            );

            CREATE TABLE IF NOT EXISTS design_params (
                param_id INTEGER PRIMARY KEY AUTOINCREMENT,
                doc_id TEXT NOT NULL REFERENCES documents(doc_id) ON DELETE CASCADE,
                source_role TEXT NOT NULL,
                param_name TEXT NOT NULL,
                value_num REAL,
                value_text TEXT NOT NULL,
                unit TEXT,
                chainage_mm INTEGER,
                code_ref_cited TEXT,
                page_no INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS normative_clauses (
                clause_id TEXT PRIMARY KEY,
                code_name TEXT NOT NULL,
                edition_year INTEGER NOT NULL,
                is_superseded INTEGER NOT NULL DEFAULT 0,
                superseded_by TEXT,
                clause_no TEXT NOT NULL,
                title TEXT NOT NULL,
                full_text TEXT NOT NULL,
                effective_date TEXT
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS normative_clauses_fts USING fts5(
                clause_id UNINDEXED,
                code_name,
                clause_no,
                title,
                full_text
            );

            CREATE TABLE IF NOT EXISTS observations (
                obs_id TEXT PRIMARY KEY,
                focus_area TEXT NOT NULL,
                severity TEXT NOT NULL,
                original_severity TEXT NOT NULL,
                title TEXT NOT NULL,
                description TEXT NOT NULL,
                chainage_start_mm INTEGER,
                chainage_end_mm INTEGER,
                extracted_val TEXT NOT NULL,
                expected_val TEXT NOT NULL,
                code_clause TEXT,
                suggested_action TEXT NOT NULL,
                confidence REAL NOT NULL,
                provenance_json TEXT NOT NULL,
                hitl_status TEXT NOT NULL DEFAULT 'Pending',
                machine_generated INTEGER NOT NULL DEFAULT 1 CHECK (machine_generated = 1),
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS evidence_links (
                evidence_id TEXT PRIMARY KEY,
                obs_id TEXT NOT NULL REFERENCES observations(obs_id) ON DELETE CASCADE,
                doc_id TEXT NOT NULL,
                doc_name TEXT NOT NULL,
                doc_role TEXT NOT NULL,
                chapter_or_schedule TEXT,
                page_no INTEGER NOT NULL,
                table_or_drawing_ref TEXT,
                cell_ref TEXT,
                bbox_json TEXT,
                crop_path TEXT,
                excerpt TEXT NOT NULL,
                chainage_mm INTEGER
            );

            CREATE TABLE IF NOT EXISTS hitl_reviews (
                review_id INTEGER PRIMARY KEY AUTOINCREMENT,
                obs_id TEXT NOT NULL REFERENCES observations(obs_id) ON DELETE CASCADE,
                reviewer_name TEXT NOT NULL,
                reviewer_role TEXT NOT NULL,
                prev_status TEXT NOT NULL,
                new_status TEXT NOT NULL,
                prev_severity TEXT NOT NULL,
                new_severity TEXT NOT NULL,
                comment TEXT NOT NULL,
                reviewed_at TEXT NOT NULL DEFAULT (datetime('now')),
                CHECK (
                    (new_status IN ('SeverityEdited', 'Dismissed', 'Deferred', 'Pending') AND length(trim(comment)) >= 10)
                    OR new_status = 'Confirmed'
                )
            );

            CREATE TABLE IF NOT EXISTS audit_log (
                seq_id INTEGER PRIMARY KEY AUTOINCREMENT,
                event_type TEXT NOT NULL,
                entity_id TEXT NOT NULL,
                actor TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                timestamp_utc TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE TRIGGER IF NOT EXISTS trg_audit_log_no_update
            BEFORE UPDATE ON audit_log
            BEGIN
                SELECT RAISE(ABORT, 'audit_log is append-only: UPDATE forbidden');
            END;

            CREATE TRIGGER IF NOT EXISTS trg_audit_log_no_delete
            BEFORE DELETE ON audit_log
            BEGIN
                SELECT RAISE(ABORT, 'audit_log is append-only: DELETE forbidden');
            END;
            "#,
        )?;
        Ok(())
    }

    pub fn insert_document(&self, doc: &DocumentRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT OR REPLACE INTO documents (doc_id, filename, sha256, role, source_format, page_count, is_scanned)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"#,
            params![
                doc.doc_id,
                doc.filename,
                doc.sha256,
                serde_json::to_string(&doc.role)?,
                serde_json::to_string(&doc.source_format)?,
                doc.page_count,
                doc.is_scanned as i32
            ],
        )?;
        Ok(())
    }

    pub fn insert_page(&self, page: &PageRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT OR REPLACE INTO pages (doc_id, page_no, ocr_used, mean_ocr_conf, text_content)
               VALUES (?1, ?2, ?3, ?4, ?5)"#,
            params![
                page.doc_id,
                page.page_no,
                page.ocr_used as i32,
                page.mean_ocr_conf,
                page.text_content
            ],
        )?;
        Ok(())
    }

    pub fn insert_chainage_segment(&self, seg: &ChainageSegmentRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT INTO chainage_segments (
                doc_id, source_role, basis, start_mm, end_mm, lane_config, tcs_type, side,
                terrain, design_speed_kmh, carriageway_w_m, paved_shoulder_w_m, median_w_m, row_w_m, page_no, raw_text
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"#,
            params![
                seg.doc_id,
                serde_json::to_string(&seg.source_role)?,
                serde_json::to_string(&seg.basis)?,
                seg.start_mm,
                seg.end_mm,
                seg.lane_config,
                seg.tcs_type,
                serde_json::to_string(&seg.side)?,
                seg.terrain,
                seg.design_speed_kmh,
                seg.carriageway_w_m,
                seg.paved_shoulder_w_m,
                seg.median_w_m,
                seg.row_w_m,
                seg.page_no,
                seg.raw_text,
            ],
        )?;
        Ok(())
    }

    pub fn insert_structure(&self, s: &StructureRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT OR REPLACE INTO structures (
                struct_id, doc_id, canonical_key, source_role, kind, struct_label, center_mm,
                start_mm, end_mm, span_config, num_spans, total_len_m, deck_width_m,
                vert_clearance_m, hfl_m, frl_m, skew_deg, page_no, drawing_no, bbox_json, crop_path
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)"#,
            params![
                s.struct_id,
                s.doc_id,
                s.canonical_key,
                serde_json::to_string(&s.source_role)?,
                serde_json::to_string(&s.kind)?,
                s.struct_label,
                s.center_mm,
                s.start_mm,
                s.end_mm,
                s.span_config,
                s.num_spans,
                s.total_len_m,
                s.deck_width_m,
                s.vert_clearance_m,
                s.hfl_m,
                s.frl_m,
                s.skew_deg,
                s.page_no,
                s.drawing_no,
                s.bbox_json,
                s.crop_path,
            ],
        )?;
        Ok(())
    }

    pub fn insert_boq_item(&self, item: &BoqItemRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT INTO boq_items (
                doc_id, sheet_name, item_no, morth_clause, description, unit, qty, rate_inr,
                amount_inr, computed_amount_inr, section, page_no, has_formula_error, raw_error
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"#,
            params![
                item.doc_id,
                item.sheet_name,
                item.item_no,
                item.morth_clause,
                item.description,
                item.unit,
                item.qty,
                item.rate_inr,
                item.amount_inr,
                item.computed_amount_inr,
                item.section,
                item.page_no,
                item.has_formula_error as i32,
                item.raw_error,
            ],
        )?;
        Ok(())
    }

    pub fn insert_design_param(&self, p: &DesignParamRecord) -> Result<()> {
        self.conn.execute(
            r#"INSERT INTO design_params (
                doc_id, source_role, param_name, value_num, value_text, unit, chainage_mm, code_ref_cited, page_no
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"#,
            params![
                p.doc_id,
                serde_json::to_string(&p.source_role)?,
                p.param_name,
                p.value_num,
                p.value_text,
                p.unit,
                p.chainage_mm,
                p.code_ref_cited,
                p.page_no,
            ],
        )?;
        Ok(())
    }

    pub fn insert_normative_clause(&self, clause: &NormativeClause) -> Result<()> {
        self.conn.execute(
            r#"INSERT OR REPLACE INTO normative_clauses (
                clause_id, code_name, edition_year, is_superseded, superseded_by, clause_no, title, full_text, effective_date
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"#,
            params![
                clause.clause_id,
                clause.code_name,
                clause.edition_year,
                clause.is_superseded as i32,
                clause.superseded_by,
                clause.clause_no,
                clause.title,
                clause.full_text,
                clause.effective_date,
            ],
        )?;
        self.conn.execute(
            "DELETE FROM normative_clauses_fts WHERE clause_id = ?1",
            params![clause.clause_id],
        )?;
        self.conn.execute(
            r#"INSERT INTO normative_clauses_fts (clause_id, code_name, clause_no, title, full_text)
               VALUES (?1, ?2, ?3, ?4, ?5)"#,
            params![
                clause.clause_id,
                clause.code_name,
                clause.clause_no,
                clause.title,
                clause.full_text,
            ],
        )?;
        Ok(())
    }

    pub fn search_normative_fts(&self, query: &str, limit: usize) -> Result<Vec<NormativeClause>> {
        let mut stmt = self.conn.prepare(
            r#"SELECT nc.clause_id, nc.code_name, nc.edition_year, nc.is_superseded,
                      nc.superseded_by, nc.clause_no, nc.title, nc.full_text, nc.effective_date
               FROM normative_clauses_fts fts
               JOIN normative_clauses nc ON nc.clause_id = fts.clause_id
               WHERE normative_clauses_fts MATCH ?1
               ORDER BY bm25(normative_clauses_fts)
               LIMIT ?2"#,
        )?;
        let rows = stmt.query_map(params![query, limit as i64], |r| {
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
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn insert_observation(&self, obs: &ReviewObservation) -> Result<()> {
        if !obs.machine_generated {
            anyhow::bail!("ReviewObservation must have machine_generated=true");
        }
        self.conn.execute(
            r#"INSERT OR REPLACE INTO observations (
                obs_id, focus_area, severity, original_severity, title, description,
                chainage_start_mm, chainage_end_mm, extracted_val, expected_val,
                code_clause, suggested_action, confidence, provenance_json, hitl_status,
                machine_generated, created_at
               ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1, ?16)"#,
            params![
                obs.observation_id,
                serde_json::to_string(&obs.focus_area)?,
                format!("{:?}", obs.severity),
                format!("{:?}", obs.original_severity),
                obs.title,
                obs.description,
                obs.chainage_start_mm,
                obs.chainage_end_mm,
                obs.extracted_value,
                obs.expected_value_or_rule,
                obs.normative_code_clause,
                obs.suggested_action,
                obs.confidence,
                serde_json::to_string(&obs.provenance)?,
                format!("{:?}", obs.hitl_status),
                obs.created_at.to_rfc3339(),
            ],
        )?;
        for ev in &obs.evidence {
            self.conn.execute(
                r#"INSERT OR REPLACE INTO evidence_links (
                    evidence_id, obs_id, doc_id, doc_name, doc_role, chapter_or_schedule,
                    page_no, table_or_drawing_ref, cell_ref, bbox_json, crop_path, excerpt, chainage_mm
                   ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"#,
                params![
                    ev.evidence_id,
                    obs.observation_id,
                    ev.doc_id,
                    ev.doc_name,
                    serde_json::to_string(&ev.doc_role)?,
                    ev.chapter_or_schedule,
                    ev.page_number,
                    ev.table_or_drawing_ref,
                    ev.cell_or_line_ref,
                    ev.bbox_norm.map(|b| serde_json::to_string(&b).unwrap_or_default()),
                    ev.crop_image_path,
                    ev.verbatim_excerpt,
                    ev.chainage_mm,
                ],
            )?;
        }
        Ok(())
    }

    pub fn transition_hitl_status(
        &mut self,
        obs_id: &str,
        reviewer_name: &str,
        reviewer_role: &str,
        new_status: HitlStatus,
        new_severity: Option<Severity>,
        comment: &str,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let (prev_status, prev_severity): (String, String) = tx.query_row(
            "SELECT hitl_status, severity FROM observations WHERE obs_id = ?1",
            params![obs_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let target_severity = new_severity
            .map(|s| format!("{s:?}"))
            .unwrap_or_else(|| prev_severity.clone());
        let new_status_str = format!("{new_status:?}");

        if reviewer_name.trim().is_empty() {
            anyhow::bail!("reviewer_name cannot be empty");
        }
        if !matches!(new_status, HitlStatus::Confirmed) && comment.trim().chars().count() < 10 {
            anyhow::bail!("rationale comment must be >= 10 characters");
        }

        tx.execute(
            "UPDATE observations SET hitl_status = ?1, severity = ?2 WHERE obs_id = ?3",
            params![new_status_str, target_severity, obs_id],
        )?;
        tx.execute(
            r#"INSERT INTO hitl_reviews (obs_id, reviewer_name, reviewer_role, prev_status, new_status, prev_severity, new_severity, comment)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"#,
            params![
                obs_id,
                reviewer_name,
                reviewer_role,
                prev_status,
                new_status_str,
                prev_severity,
                target_severity,
                comment,
            ],
        )?;
        let payload = serde_json::json!({
            "prev_status": prev_status,
            "new_status": new_status_str,
            "prev_severity": prev_severity,
            "new_severity": target_severity,
            "comment": comment,
        });
        tx.execute(
            "INSERT INTO audit_log (event_type, entity_id, actor, payload_json) VALUES ('HITL_TRANSITION', ?1, ?2, ?3)",
            params![obs_id, reviewer_name, payload.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn observation_count(&self) -> Result<usize> {
        let c: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM observations", [], |r| r.get(0))?;
        Ok(c as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpr_core::{EvidenceRef, FocusArea, Provenance};

    #[test]
    fn enforces_audit_log_immutability_and_hitl_guards() {
        let mut kg = DprKnowledgeGraph::open_in_memory().unwrap();
        let obs = ReviewObservation::new_machine(
            FocusArea::ScheduleCrossCheck,
            Severity::Critical,
            "Schedule B vs GAD mismatch",
            "Span arrangement differs",
            Some(130_250_000),
            None,
            "1 x 20m",
            "1 x 25m",
            Some("IRC:SP:84-2019".into()),
            "Reconcile GAD with Schedule B",
            1.0,
            Provenance::CrossDocumentGraph {
                check_id: "SCH-X-05".into(),
            },
            vec![EvidenceRef {
                evidence_id: "ev-1".into(),
                doc_id: "doc-sb".into(),
                doc_name: "Schedule B".into(),
                doc_role: DprDocumentRole::ScheduleB,
                chapter_or_schedule: Some("2.9.2".into()),
                page_number: 11,
                table_or_drawing_ref: Some("VUP Table".into()),
                cell_or_line_ref: Some("Row 1".into()),
                bbox_norm: None,
                crop_image_path: None,
                verbatim_excerpt: "130+250 | 1 x 20 | 5.5".into(),
                chainage_mm: Some(130_250_000),
            }],
        );
        kg.insert_observation(&obs).unwrap();

        // Short comment rejected for Dismissed
        assert!(kg
            .transition_hitl_status(
                &obs.observation_id,
                "Officer X",
                "NHAI",
                HitlStatus::Dismissed,
                None,
                "too short"
            )
            .is_err());

        // Valid transition writes audit_log
        kg.transition_hitl_status(
            &obs.observation_id,
            "Officer X",
            "NHAI",
            HitlStatus::SeverityEdited,
            Some(Severity::Major),
            "Revised after checking addendum",
        )
        .unwrap();

        // Audit log UPDATE/DELETE must abort
        assert!(kg
            .conn()
            .execute("UPDATE audit_log SET actor = 'tamper'", [])
            .is_err());
        assert!(kg.conn().execute("DELETE FROM audit_log", []).is_err());
    }

    #[test]
    fn fts5_normative_search_works() {
        let kg = DprKnowledgeGraph::open_in_memory().unwrap();
        kg.insert_normative_clause(&NormativeClause {
            clause_id: "irc-sp84-2.10.2".into(),
            code_name: "IRC:SP:84-2019".into(),
            edition_year: 2019,
            is_superseded: false,
            superseded_by: None,
            clause_no: "2.10.2".into(),
            title: "Vehicular Underpass Clearance".into(),
            full_text: "Minimum vertical clearance for VUP shall be 5.5 metres".into(),
            effective_date: Some("2019-01-01".into()),
        })
        .unwrap();
        let hits = kg.search_normative_fts("vertical clearance VUP", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].clause_no, "2.10.2");
    }
}
