use anyhow::Result;
use dpr_core::{HitlStatus, ReviewObservation, Severity};
use dpr_kg::DprKnowledgeGraph;
use rust_xlsxwriter::{Format, Workbook};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tiny_http::{Header, Method, Response, Server};

const LOGO_DARK_PNG: &[u8] = include_bytes!("../../../../assets/logo-dark.png");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub project_title: String,
    pub total_observations: usize,
    pub critical: usize,
    pub major: usize,
    pub minor: usize,
    pub advisory: usize,
}

pub fn export_all_reports(
    out_dir: &Path,
    project_title: &str,
    observations: &[ReviewObservation],
) -> Result<ReportSummary> {
    std::fs::create_dir_all(out_dir)?;
    let summary = summarize(project_title, observations);

    // 1. JSON report
    let json_path = out_dir.join("review_report.json");
    let json_payload = serde_json::json!({
        "summary": summary,
        "machine_generated_notice": "All findings are AI/Rule-assisted and require NHAI Officer verification.",
        "observations": observations,
    });
    std::fs::write(&json_path, serde_json::to_string_pretty(&json_payload)?)?;

    // 2. CSV observations
    let csv_path = out_dir.join("review_observations.csv");
    let mut wtr = csv::Writer::from_path(&csv_path)?;
    wtr.write_record([
        "Observation ID",
        "Severity",
        "Focus Area",
        "Title",
        "Chainage Start (km)",
        "Extracted Value",
        "Expected / Rule",
        "Normative Clause",
        "Evidence Source(s)",
        "Suggested Action",
        "HITL Status",
        "Machine Generated",
    ])?;
    for o in observations {
        let ev_str = o
            .evidence
            .iter()
            .map(|e| format!("{} (p.{})", e.doc_name, e.page_number))
            .collect::<Vec<_>>()
            .join("; ");
        wtr.write_record([
            &o.observation_id,
            &format!("{:?}", o.severity),
            &format!("{:?}", o.focus_area),
            &o.title,
            &o.chainage_start_mm
                .map(|m| format!("{:.3}", m as f64 / 1_000_000.0))
                .unwrap_or_default(),
            &o.extracted_value,
            &o.expected_value_or_rule,
            o.normative_code_clause.as_deref().unwrap_or(""),
            &ev_str,
            &o.suggested_action,
            &format!("{:?}", o.hitl_status),
            &o.machine_generated.to_string(),
        ])?;
    }
    wtr.flush()?;

    // 3. Markdown Appraisal Report
    let md_path = out_dir.join("appraisal_report.md");
    let mut md = File::create(&md_path)?;
    writeln!(md, "# NHAI DPR Appraisal Report — {project_title}\n")?;
    writeln!(
        md,
        "> **Advisory Notice:** All findings below are marked `[AI-Assisted / Pending Officer Review]` (`machine_generated = true`). Statutory appraisal decisions remain with the NHAI Reviewing Officer and Appraisal Committee.\n"
    )?;
    writeln!(
        md,
        "- **Total Observations:** {}\n- **Critical:** {} | **Major:** {} | **Minor:** {} | **Advisory:** {}\n",
        summary.total_observations, summary.critical, summary.major, summary.minor, summary.advisory
    )?;
    writeln!(md, "| # | Severity | Title | Extracted | Expected / Rule | Clause | Evidence | Status |")?;
    writeln!(md, "|---|---|---|---|---|---|---|---|")?;
    for (idx, o) in observations.iter().enumerate() {
        let ev = o
            .evidence
            .iter()
            .map(|e| format!("{} p.{}", e.doc_name, e.page_number))
            .collect::<Vec<_>>()
            .join("; ");
        writeln!(
            md,
            "| {} | **{:?}** | {} | {} | {} | {} | {} | {:?} |",
            idx + 1,
            o.severity,
            o.title.replace('|', "/"),
            o.extracted_value.replace('|', "/"),
            o.expected_value_or_rule.replace('|', "/"),
            o.normative_code_clause.as_deref().unwrap_or("-"),
            if ev.is_empty() { "-" } else { &ev },
            o.hitl_status
        )?;
    }

    // 4. Standalone Offline HTML5 Workbench Report (Windows 7 Firefox 115 ESR / Chrome 109 compatible)
    let html_path = out_dir.join("appraisal_report.html");
    std::fs::write(&html_path, render_html_workbench(&summary, observations))?;

    // 5. NHAI Appraisal Committee Multi-Tab Excel Workbook (.xlsx)
    export_xlsx_observations(&out_dir.join("review_observations.xlsx"), &summary, observations)?;

    Ok(summary)
}

fn export_xlsx_observations(
    path: &Path,
    summary: &ReportSummary,
    observations: &[ReviewObservation],
) -> Result<()> {
    let mut wb = Workbook::new();
    let hdr_fmt = Format::new().set_bold();

    let ws_sum = wb.add_worksheet();
    ws_sum.set_name("Summary")?;
    ws_sum.write_string_with_format(0, 0, "Project", &hdr_fmt)?;
    ws_sum.write_string(0, 1, &summary.project_title)?;
    ws_sum.write_string_with_format(1, 0, "Total Observations (AI-Assisted)", &hdr_fmt)?;
    ws_sum.write_number(1, 1, summary.total_observations as f64)?;
    ws_sum.write_string_with_format(2, 0, "Critical", &hdr_fmt)?;
    ws_sum.write_number(2, 1, summary.critical as f64)?;
    ws_sum.write_string_with_format(3, 0, "Major", &hdr_fmt)?;
    ws_sum.write_number(3, 1, summary.major as f64)?;
    ws_sum.write_string_with_format(4, 0, "Minor", &hdr_fmt)?;
    ws_sum.write_number(4, 1, summary.minor as f64)?;
    ws_sum.write_string_with_format(5, 0, "Advisory", &hdr_fmt)?;
    ws_sum.write_number(5, 1, summary.advisory as f64)?;

    let ws = wb.add_worksheet();
    ws.set_name("Observations")?;
    let headers = [
        "Severity",
        "Focus Area",
        "Title",
        "Chainage (km)",
        "Extracted Value",
        "Expected / Rule",
        "Normative Clause",
        "Evidence Source",
        "Suggested Action",
        "HITL Status",
        "Machine Generated",
    ];
    for (col, h) in headers.iter().enumerate() {
        ws.write_string_with_format(0, col as u16, *h, &hdr_fmt)?;
    }
    for (idx, o) in observations.iter().enumerate() {
        let r = (idx + 1) as u32;
        let ev_str = o
            .evidence
            .iter()
            .map(|e| format!("{} (p.{})", e.doc_name, e.page_number))
            .collect::<Vec<_>>()
            .join("; ");
        ws.write_string(r, 0, format!("{:?}", o.severity))?;
        ws.write_string(r, 1, format!("{:?}", o.focus_area))?;
        ws.write_string(r, 2, &o.title)?;
        ws.write_string(
            r,
            3,
            o.chainage_start_mm
                .map(|m| format!("{:.3}", m as f64 / 1_000_000.0))
                .unwrap_or_default(),
        )?;
        ws.write_string(r, 4, &o.extracted_value)?;
        ws.write_string(r, 5, &o.expected_value_or_rule)?;
        ws.write_string(r, 6, o.normative_code_clause.as_deref().unwrap_or(""))?;
        ws.write_string(r, 7, &ev_str)?;
        ws.write_string(r, 8, &o.suggested_action)?;
        ws.write_string(r, 9, format!("{:?}", o.hitl_status))?;
        ws.write_boolean(r, 10, o.machine_generated)?;
    }

    wb.save(path)?;
    Ok(())
}

fn summarize(project_title: &str, obs: &[ReviewObservation]) -> ReportSummary {
    let mut s = ReportSummary {
        project_title: project_title.to_string(),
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

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render_html_workbench(summary: &ReportSummary, obs: &[ReviewObservation]) -> String {
    // Compute chainage strip bounds
    let mut min_mm = i64::MAX;
    let mut max_mm = i64::MIN;
    for o in obs {
        if let Some(c) = o.chainage_start_mm {
            min_mm = min_mm.min(c);
            max_mm = max_mm.max(c);
        }
        if let Some(c) = o.chainage_end_mm {
            max_mm = max_mm.max(c);
        }
    }
    let has_chainages = min_mm < i64::MAX && max_mm >= min_mm;
    let span_mm = if has_chainages {
        (max_mm - min_mm).max(1_000_000)
    } else {
        1
    };

    let strip_pins = if has_chainages {
        obs.iter()
            .filter_map(|o| {
                let c = o.chainage_start_mm?;
                let pct = (((c - min_mm) as f64 / span_mm as f64) * 96.0 + 2.0).clamp(1.0, 98.0);
                let sev = format!("{:?}", o.severity);
                let km_str = format!("{:.3}", c as f64 / 1_000_000.0);
                Some(format!(
                    "<button class='pin pin-{sev}' style='left:{pct:.2}%' title='Km {km_str} — {}' onclick=\"focusObs('{}')\"></button>",
                    html_escape(&o.title),
                    html_escape(&o.observation_id)
                ))
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };

    let strip_section = if has_chainages {
        format!(
            "<div class='strip-box'>
               <div class='strip-head'><strong>Linear Chainage Strip Map</strong> (Km {:.3} to Km {:.3}) — Click pin to jump to observation</div>
               <div class='strip-track'>
                 <div class='strip-line'></div>
                 {strip_pins}
               </div>
             </div>",
            min_mm as f64 / 1_000_000.0,
            max_mm as f64 / 1_000_000.0
        )
    } else {
        String::new()
    };

    let rows_html = obs
        .iter()
        .map(|o| {
            let sev = format!("{:?}", o.severity);
            let status = format!("{:?}", o.hitl_status);
            let ev_html = if o.evidence.is_empty() {
                "<span class='muted'>Corpus / Inventory check</span>".to_string()
            } else {
                o.evidence
                    .iter()
                    .map(|e| {
                        let crop_html = e
                            .crop_image_path
                            .as_ref()
                            .map(|p| format!("<div><img class='crop-thumb' src='{}' alt='evidence crop'/></div>", html_escape(p)))
                            .unwrap_or_default();
                        format!(
                            "<div><strong>{}</strong> (p.{}): <code>{}</code>{crop_html}</div>",
                            html_escape(&e.doc_name),
                            e.page_number,
                            html_escape(&e.verbatim_excerpt)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("")
            };
            format!(
                "<tr id='row-{}' data-sev='{sev}' data-status='{status}'>
                  <td><span class='badge sev-{sev}'>{sev}</span></td>
                  <td>
                    <strong>{}</strong>
                    <div class='muted'>{}</div>
                    <span class='ai-tag'>AI-Assisted • <span id='st-{}'>{status}</span></span>
                  </td>
                  <td>{}</td>
                  <td>{}</td>
                  <td>{}</td>
                  <td>{ev_html}</td>
                  <td>{}</td>
                  <td class='hitl-col'>
                    <button class='btn-ok' onclick=\"submitHitl('{}','Confirmed',null)\">Confirm</button>
                    <button class='btn-warn' onclick=\"promptHitl('{}','SeverityEdited')\">Edit Sev</button>
                    <button class='btn-muted' onclick=\"promptHitl('{}','Dismissed')\">Dismiss</button>
                  </td>
                </tr>",
                html_escape(&o.observation_id),
                html_escape(&o.title),
                html_escape(&o.description),
                html_escape(&o.observation_id),
                html_escape(&o.extracted_value),
                html_escape(&o.expected_value_or_rule),
                html_escape(o.normative_code_clause.as_deref().unwrap_or("-")),
                html_escape(&o.suggested_action),
                html_escape(&o.observation_id),
                html_escape(&o.observation_id),
                html_escape(&o.observation_id),
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<link rel="icon" type="image/png" href="/logo.png" />
<title>DRISHTI — NHAI DPR Scrutiny Workbench — {title}</title>
<style>
  body {{ font-family: Segoe UI, Arial, sans-serif; margin: 20px; background: #f6f8fa; color: #1f2328; }}
  .header {{ background: #0d3b66; color: #fff; padding: 16px 20px; border-radius: 6px; display: flex; justify-content: space-between; align-items: center; }}
  .cards {{ display: flex; gap: 12px; margin: 14px 0; flex-wrap: wrap; }}
  .card {{ background: #fff; border: 1px solid #d0d7de; border-radius: 6px; padding: 10px 16px; min-width: 120px; }}
  .card b {{ font-size: 22px; display: block; }}
  .strip-box {{ background: #fff; border: 1px solid #d0d7de; border-radius: 6px; padding: 12px 16px; margin-bottom: 14px; }}
  .strip-head {{ font-size: 13px; margin-bottom: 10px; }}
  .strip-track {{ position: relative; height: 28px; background: #f0f3f6; border-radius: 4px; }}
  .strip-line {{ position: absolute; top: 13px; left: 2%; right: 2%; height: 2px; background: #8c959f; }}
  .pin {{ position: absolute; top: 6px; width: 14px; height: 14px; border-radius: 50%; border: 2px solid #fff; cursor: pointer; transform: translateX(-50%); padding: 0; }}
  .pin-Critical {{ background: #cf222e; }}
  .pin-Major {{ background: #d97706; }}
  .pin-Minor {{ background: #0969da; }}
  .pin-Advisory {{ background: #57606a; }}
  .filters {{ margin-bottom: 10px; }}
  .filters button {{ padding: 6px 12px; margin-right: 6px; border: 1px solid #d0d7de; background: #fff; cursor: pointer; border-radius: 4px; }}
  table {{ width: 100%; border-collapse: collapse; background: #fff; font-size: 13px; }}
  th, td {{ border: 1px solid #d0d7de; padding: 8px 10px; text-align: left; vertical-align: top; }}
  th {{ background: #eaeef2; }}
  .badge {{ padding: 2px 8px; border-radius: 12px; font-weight: bold; font-size: 11px; color: #fff; display: inline-block; }}
  .sev-Critical {{ background: #cf222e; }}
  .sev-Major {{ background: #d97706; }}
  .sev-Minor {{ background: #0969da; }}
  .sev-Advisory {{ background: #57606a; }}
  .ai-tag {{ display: inline-block; margin-top: 4px; font-size: 11px; background: #ddf4ff; color: #0969da; padding: 1px 6px; border-radius: 4px; }}
  .muted {{ color: #57606a; font-size: 12px; margin-top: 3px; }}
  code {{ background: #f6f8fa; padding: 1px 4px; border-radius: 3px; }}
  .hitl-col button {{ display: block; width: 100%; margin-bottom: 4px; padding: 4px 6px; font-size: 11px; border-radius: 4px; border: 1px solid #d0d7de; cursor: pointer; }}
  .btn-ok {{ background: #dafbe1; color: #116329; }}
  .btn-warn {{ background: #fff8c5; color: #7d4e00; }}
  .btn-muted {{ background: #f6f8fa; color: #57606a; }}
  .crop-thumb {{ max-width: 180px; margin-top: 4px; border: 1px solid #d0d7de; }}
  tr.flash {{ outline: 3px solid #0969da; background: #eef6ff; }}
</style>
</head>
<body>
  <div class="header">
    <div style="display:flex;align-items:center;gap:14px">
      <img src="/logo.png" alt="DRISHTI" style="height:48px;width:auto" />
      <div>
        <h2 style="margin:0">DRISHTI — NHAI DPR Scrutiny &amp; Validation Workbench</h2>
        <div style="font-size:13px;margin-top:4px">Project: <strong>{title}</strong> | Offline Local Mode • Machine Findings Marked for Officer Review</div>
      </div>
    </div>
    <div>
      Officer: <input id="officerName" value="NHAI Appraisal Officer" style="padding:4px 8px;border-radius:4px;border:none;" />
    </div>
  </div>
  <div class="cards">
    <div class="card">Total<b>{tot}</b></div>
    <div class="card" style="border-left:4px solid #cf222e">Critical<b>{crit}</b></div>
    <div class="card" style="border-left:4px solid #d97706">Major<b>{maj}</b></div>
    <div class="card" style="border-left:4px solid #0969da">Minor<b>{min}</b></div>
    <div class="card" style="border-left:4px solid #57606a">Advisory<b>{adv}</b></div>
  </div>
  {strip_section}
  <div class="filters">
    Filter Severity:
    <button onclick="filterSev('ALL')">All</button>
    <button onclick="filterSev('Critical')">Critical</button>
    <button onclick="filterSev('Major')">Major</button>
    <button onclick="filterSev('Minor')">Minor</button>
    <button onclick="filterSev('Advisory')">Advisory</button>
  </div>
  <table>
    <thead>
      <tr><th>Severity</th><th>Observation</th><th>Extracted</th><th>Expected / Rule</th><th>Code Clause</th><th>Source Evidence</th><th>Suggested Action</th><th>Officer Review</th></tr>
    </thead>
    <tbody id="obsBody">
      {rows_html}
    </tbody>
  </table>
<script>
function filterSev(s) {{
  var rows = document.querySelectorAll('#obsBody tr');
  for (var i = 0; i < rows.length; i++) {{
    rows[i].style.display = (s === 'ALL' || rows[i].getAttribute('data-sev') === s) ? '' : 'none';
  }}
}}
function focusObs(id) {{
  filterSev('ALL');
  var el = document.getElementById('row-' + id);
  if (el) {{
    el.scrollIntoView({{behavior: 'smooth', block: 'center'}});
    el.className = 'flash';
    setTimeout(function() {{ el.className = ''; }}, 2200);
  }}
}}
function promptHitl(id, status) {{
  var newSev = null;
  if (status === 'SeverityEdited') {{
    newSev = prompt('Enter new severity (Critical, Major, Minor, Advisory):', 'Major');
    if (!newSev) return;
  }}
  var comment = prompt('Officer rationale required (min 10 characters):', '');
  if (!comment || comment.trim().length < 10) {{
    alert('Rationale must be at least 10 characters.');
    return;
  }}
  submitHitl(id, status, newSev, comment);
}}
function submitHitl(id, status, newSev, comment) {{
  var name = document.getElementById('officerName').value || 'NHAI Officer';
  var payload = {{
    obs_id: id,
    reviewer_name: name,
    reviewer_role: 'Scrutiny Officer',
    new_status: status,
    new_severity: newSev,
    comment: comment || 'Confirmed by officer'
  }};
  var xhr = new XMLHttpRequest();
  xhr.open('POST', '/api/hitl', true);
  xhr.setRequestHeader('Content-Type', 'application/json');
  xhr.onreadystatechange = function() {{
    if (xhr.readyState === 4) {{
      if (xhr.status === 200) {{
        var stEl = document.getElementById('st-' + id);
        if (stEl) stEl.textContent = status + (newSev ? ' (' + newSev + ')' : '');
      }} else {{
        alert('Server error (or viewing static HTML offline): ' + xhr.responseText);
      }}
    }}
  }};
  xhr.send(JSON.stringify(payload));
}}
</script>
</body>
</html>"#,
        title = html_escape(&summary.project_title),
        tot = summary.total_observations,
        crit = summary.critical,
        maj = summary.major,
        min = summary.minor,
        adv = summary.advisory,
    )
}

#[derive(Debug, Deserialize)]
pub struct HitlUpdatePayload {
    pub obs_id: String,
    pub reviewer_name: String,
    pub reviewer_role: String,
    pub new_status: HitlStatus,
    pub new_severity: Option<Severity>,
    pub comment: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct LiveWorkbenchState {
    pub percent: u8,
    pub stage: String,
    pub detail: String,
    pub logs: Vec<String>,
    pub done: bool,
    pub error: Option<String>,
    #[serde(skip_serializing)]
    pub html: Option<String>,
    #[serde(skip_serializing)]
    pub observations_json: Option<String>,
}

impl LiveWorkbenchState {
    pub fn push(&mut self, percent: u8, stage: &str, detail: impl Into<String>) {
        let msg = detail.into();
        self.percent = percent.min(100);
        self.stage = stage.to_string();
        self.detail = msg.clone();
        self.logs.push(format!("[{percent:>3}%] [{stage}] {msg}"));
        if self.logs.len() > 80 {
            let drain = self.logs.len() - 80;
            self.logs.drain(0..drain);
        }
    }
}

fn render_live_progress_html(title: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><link rel="icon" type="image/png" href="/logo.png"><title>DRISHTI — {title}</title>
<style>
body{{font-family:Segoe UI,Arial,sans-serif;background:#0f172a;color:#e2e8f0;margin:0;padding:40px 20px}}
.card{{max-width:780px;margin:0 auto;background:#1e293b;border:1px solid #334155;border-radius:12px;padding:28px;box-shadow:0 12px 30px rgba(0,0,0,.35)}}
.brand{{display:flex;align-items:center;gap:14px;margin-bottom:16px}}
.brand img{{height:48px;width:auto}}
h1{{margin:0 0 4px;font-size:22px;color:#f8fafc}}
.sub{{color:#94a3b8;font-size:14px}}
.bar-bg{{height:22px;background:#0f172a;border-radius:999px;overflow:hidden;border:1px solid #334155}}
.bar-fill{{height:100%;width:5%;background:linear-gradient(90deg,#2563eb,#06b6d4);transition:width .35s ease}}
.meta{{display:flex;justify-content:space-between;margin-top:10px;font-size:14px;font-weight:600}}
.stage{{color:#38bdf8}}
.detail{{margin-top:12px;font-size:14px;color:#cbd5e1}}
.logs{{margin-top:18px;background:#020617;border:1px solid #1e293b;border-radius:8px;padding:14px;height:260px;overflow-y:auto;font-family:Consolas,monospace;font-size:12px;line-height:1.5;color:#94a3b8;white-space:pre-wrap}}
</style></head><body>
<div class="card">
<div class="brand"><img src="/logo.png" alt="DRISHTI" /><div><h1>DRISHTI — Offline DPR Review &amp; Validation</h1><div class="sub">{title} (NHAI Hackathon 8.0 • 100% Local AI)</div></div></div>
<div class="bar-bg"><div class="bar-fill" id="bar"></div></div>
<div class="meta"><span class="stage" id="stage">Initializing...</span><span id="pct">0%</span></div>
<div class="detail" id="detail">Starting local pipeline...</div>
<div class="logs" id="logs">Waiting for pipeline events...</div>
</div>
<script>
async function poll(){{
  try{{
    const r = await fetch('/api/progress', {{cache:'no-store'}});
    if(!r.ok) return;
    const d = await r.json();
    document.getElementById('bar').style.width = d.percent + '%';
    document.getElementById('pct').textContent = d.percent + '%';
    document.getElementById('stage').textContent = d.stage;
    document.getElementById('detail').textContent = d.error ? ('Error: ' + d.error) : d.detail;
    const lg = document.getElementById('logs');
    if(d.logs && d.logs.length){{ lg.textContent = d.logs.join('\n'); lg.scrollTop = lg.scrollHeight; }}
    if(d.done){{ setTimeout(() => window.location.reload(), 400); return; }}
  }}catch(e){{}}
  setTimeout(poll, 700);
}}
poll();
</script></body></html>"#
    )
}

/// Lightweight synchronous HTTP server (`tiny_http`) for Windows 7-safe localhost HITL triage.
pub fn serve_hitl_workbench(
    bind_addr: &str,
    kg: Arc<Mutex<DprKnowledgeGraph>>,
    html: String,
    observations_json: String,
    crops_dir: Option<&Path>,
) -> Result<()> {
    let state = Arc::new(Mutex::new(LiveWorkbenchState {
        percent: 100,
        stage: "Complete".into(),
        detail: "Audit complete".into(),
        logs: vec![],
        done: true,
        error: None,
        html: Some(html),
        observations_json: Some(observations_json),
    }));
    serve_live_workbench(bind_addr, "NHAI DPR Appraisal", kg, state, crops_dir)
}

/// Serves live progress updates during audit and automatically switches to the HITL workbench at 100%.
pub fn serve_live_workbench(
    bind_addr: &str,
    project_title: &str,
    kg: Arc<Mutex<DprKnowledgeGraph>>,
    state: Arc<Mutex<LiveWorkbenchState>>,
    crops_dir: Option<&Path>,
) -> Result<()> {
    let server = Server::http(bind_addr).map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("HITL Workbench listening at http://{bind_addr}/ (Ctrl+C to stop)");
    let progress_html = render_live_progress_html(project_title);
    for mut request in server.incoming_requests() {
        let url = request.url().to_string();
        match (request.method(), url.as_str()) {
            (&Method::Get, "/") => {
                let body = state
                    .lock()
                    .ok()
                    .and_then(|s| s.html.clone())
                    .unwrap_or_else(|| progress_html.clone());
                let mut resp = Response::from_string(body);
                if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]) {
                    resp.add_header(h);
                }
                let _ = request.respond(resp);
            }
            (&Method::Get, "/logo.png") => {
                let mut resp = Response::from_data(LOGO_DARK_PNG.to_vec());
                if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"image/png"[..]) {
                    resp.add_header(h);
                }
                let _ = request.respond(resp);
            }
            (&Method::Get, "/api/progress") => {
                let json = state
                    .lock()
                    .ok()
                    .and_then(|s| serde_json::to_string(&*s).ok())
                    .unwrap_or_else(|| r#"{"percent":0,"stage":"Running","detail":"","logs":[],"done":false}"#.to_string());
                let mut resp = Response::from_string(json);
                if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]) {
                    resp.add_header(h);
                }
                let _ = request.respond(resp);
            }
            (&Method::Get, "/api/observations") => {
                let body = state
                    .lock()
                    .ok()
                    .and_then(|s| s.observations_json.clone())
                    .unwrap_or_else(|| "[]".to_string());
                let mut resp = Response::from_string(body);
                if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]) {
                    resp.add_header(h);
                }
                let _ = request.respond(resp);
            }
            (&Method::Get, path) if path.starts_with("/crops/") => {
                let fname = path.trim_start_matches("/crops/");
                let safe_name = Path::new(fname).file_name();
                if let (Some(dir), Some(name)) = (crops_dir, safe_name) {
                    let full = dir.join(name);
                    if full.exists() {
                        if let Ok(bytes) = std::fs::read(&full) {
                            let mut resp = Response::from_data(bytes);
                            if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"image/png"[..]) {
                                resp.add_header(h);
                            }
                            let _ = request.respond(resp);
                            continue;
                        }
                    }
                }
                let _ = request.respond(Response::from_string("Not Found").with_status_code(404));
            }
            (&Method::Post, "/api/hitl") => {
                let mut body = String::new();
                let _ = request.as_reader().read_to_string(&mut body);
                let result = serde_json::from_str::<HitlUpdatePayload>(&body).map_err(|e| anyhow::anyhow!("{e}")).and_then(|p| {
                    let mut guard = kg.lock().map_err(|_| anyhow::anyhow!("lock poisoned"))?;
                    guard.transition_hitl_status(
                        &p.obs_id,
                        &p.reviewer_name,
                        &p.reviewer_role,
                        p.new_status,
                        p.new_severity,
                        &p.comment,
                    )
                });
                let resp = match result {
                    Ok(()) => Response::from_string(r#"{"ok":true}"#).with_status_code(200),
                    Err(e) => Response::from_string(format!(r#"{{"ok":false,"error":"{e}"}}"#)).with_status_code(400),
                };
                let _ = request.respond(resp);
            }
            _ => {
                let _ = request.respond(Response::from_string("Not Found").with_status_code(404));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpr_core::{FocusArea, Provenance};

    #[test]
    fn exports_json_csv_md_and_html_cleanly() {
        let dir = std::env::temp_dir().join("nhai_dpr_hitl_test");
        let _ = std::fs::remove_dir_all(&dir);
        let obs = vec![ReviewObservation::new_machine(
            FocusArea::TechnicalValidation,
            Severity::Critical,
            "Test Critical Flag",
            "Sample description",
            Some(120_000_000),
            None,
            "4.9 m",
            ">= 5.5 m",
            Some("IRC:SP:84-2019 Clause 2.10.2".into()),
            "Fix clearance",
            1.0,
            Provenance::DeterministicRule {
                rule_id: "IRC-STR-001".into(),
            },
            vec![],
        )];
        let sum = export_all_reports(&dir, "NH-753B Test", &obs).unwrap();
        assert_eq!(sum.critical, 1);
        assert!(dir.join("review_report.json").exists());
        assert!(dir.join("review_observations.csv").exists());
        assert!(dir.join("appraisal_report.md").exists());
        assert!(dir.join("appraisal_report.html").exists());
        assert!(dir.join("review_observations.xlsx").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
