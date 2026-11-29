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
  * {{ box-sizing: border-box; }}
  body {{ font-family: "Segoe UI", -apple-system, BlinkMacSystemFont, Roboto, Arial, sans-serif; margin: 0; padding: 24px; background: #f1f5f9; color: #0f172a; line-height: 1.45; }}
  .wrap {{ max-width: 1460px; margin: 0 auto; }}
  .header {{ background: linear-gradient(135deg, #0b1f3a 0%, #0f3564 58%, #155e75 100%); color: #fff; padding: 20px 24px; border-radius: 12px; display: flex; justify-content: space-between; align-items: center; gap: 16px; flex-wrap: wrap; box-shadow: 0 10px 25px rgba(11,31,58,.18); }}
  .header-sub {{ font-size: 13px; color: #cbd5e1; margin-top: 4px; }}
  .pill-badge {{ display: inline-block; background: rgba(255,255,255,.14); border: 1px solid rgba(255,255,255,.22); padding: 2px 8px; border-radius: 999px; font-size: 11px; margin-left: 6px; color: #e0f2fe; }}
  .officer-box {{ background: rgba(255,255,255,.12); padding: 8px 12px; border-radius: 8px; font-size: 13px; border: 1px solid rgba(255,255,255,.18); }}
  .officer-box input {{ padding: 5px 10px; border-radius: 6px; border: none; margin-left: 6px; font-size: 13px; outline: none; }}
  .cards {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 14px; margin: 18px 0; }}
  .card {{ background: #fff; border: 1px solid #e2e8f0; border-radius: 10px; padding: 14px 18px; box-shadow: 0 1px 3px rgba(15,23,42,.06); transition: transform .15s ease, box-shadow .15s ease; }}
  .card:hover {{ transform: translateY(-2px); box-shadow: 0 6px 16px rgba(15,23,42,.08); }}
  .card-lbl {{ font-size: 12px; font-weight: 600; color: #64748b; text-transform: uppercase; letter-spacing: .04em; }}
  .card b {{ font-size: 26px; display: block; margin-top: 4px; color: #0f172a; }}
  .strip-box {{ background: #fff; border: 1px solid #e2e8f0; border-radius: 10px; padding: 16px 18px; margin-bottom: 16px; box-shadow: 0 1px 3px rgba(15,23,42,.06); }}
  .strip-head {{ font-size: 13px; color: #334155; margin-bottom: 12px; }}
  .strip-track {{ position: relative; height: 32px; background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 999px; }}
  .strip-line {{ position: absolute; top: 15px; left: 2%; right: 2%; height: 2px; background: #94a3b8; }}
  .pin {{ position: absolute; top: 8px; width: 15px; height: 15px; border-radius: 50%; border: 2px solid #fff; cursor: pointer; transform: translateX(-50%); padding: 0; box-shadow: 0 1px 4px rgba(0,0,0,.3); transition: transform .15s ease; }}
  .pin:hover {{ transform: translateX(-50%) scale(1.3); }}
  .pin-Critical {{ background: #dc2626; }}
  .pin-Major {{ background: #d97706; }}
  .pin-Minor {{ background: #2563eb; }}
  .pin-Advisory {{ background: #64748b; }}
  .toolbar {{ display: flex; justify-content: space-between; align-items: center; gap: 12px; flex-wrap: wrap; margin-bottom: 14px; background: #fff; padding: 12px 16px; border-radius: 10px; border: 1px solid #e2e8f0; box-shadow: 0 1px 3px rgba(15,23,42,.05); }}
  .filters {{ display: flex; align-items: center; gap: 6px; flex-wrap: wrap; font-size: 13px; font-weight: 600; color: #475569; }}
  .filters button {{ padding: 6px 13px; border: 1px solid #cbd5e1; background: #f8fafc; color: #334155; cursor: pointer; border-radius: 999px; font-size: 12px; font-weight: 600; transition: all .15s ease; }}
  .filters button:hover {{ background: #e2e8f0; }}
  .filters button.active {{ background: #0f3564; color: #fff; border-color: #0f3564; }}
  .search-input {{ padding: 7px 14px; border: 1px solid #cbd5e1; border-radius: 999px; font-size: 13px; width: 290px; max-width: 100%; outline: none; background: #f8fafc; }}
  .search-input:focus {{ border-color: #2563eb; background: #fff; box-shadow: 0 0 0 3px rgba(37,99,235,.12); }}
  .table-wrap {{ background: #fff; border: 1px solid #e2e8f0; border-radius: 10px; overflow-x: auto; box-shadow: 0 2px 8px rgba(15,23,42,.06); }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
  th, td {{ border-bottom: 1px solid #e2e8f0; padding: 11px 12px; text-align: left; vertical-align: top; }}
  th {{ background: #f8fafc; color: #334155; font-weight: 700; font-size: 12px; text-transform: uppercase; letter-spacing: .03em; position: sticky; top: 0; }}
  tbody tr:hover {{ background: #f8fafc; }}
  .badge {{ padding: 3px 10px; border-radius: 999px; font-weight: 700; font-size: 11px; color: #fff; display: inline-block; letter-spacing: .02em; }}
  .sev-Critical {{ background: #dc2626; }}
  .sev-Major {{ background: #d97706; }}
  .sev-Minor {{ background: #2563eb; }}
  .sev-Advisory {{ background: #64748b; }}
  .ai-tag {{ display: inline-block; margin-top: 5px; font-size: 11px; font-weight: 600; background: #e0f2fe; color: #0369a1; padding: 2px 8px; border-radius: 999px; }}
  .muted {{ color: #64748b; font-size: 12px; margin-top: 4px; }}
  code {{ background: #f1f5f9; color: #0f172a; padding: 2px 6px; border-radius: 4px; font-family: Consolas, monospace; font-size: 12px; }}
  .hitl-col {{ min-width: 110px; }}
  .hitl-col button {{ display: block; width: 100%; margin-bottom: 5px; padding: 5px 8px; font-size: 11px; font-weight: 600; border-radius: 6px; border: 1px solid transparent; cursor: pointer; transition: filter .15s ease; }}
  .hitl-col button:hover {{ filter: brightness(.95); }}
  .btn-ok {{ background: #dcfce7; color: #166534; border-color: #bbf7d0 !important; }}
  .btn-warn {{ background: #fef3c7; color: #92400e; border-color: #fde68a !important; }}
  .btn-muted {{ background: #f1f5f9; color: #475569; border-color: #cbd5e1 !important; }}
  .crop-thumb {{ max-width: 180px; margin-top: 6px; border: 1px solid #cbd5e1; border-radius: 6px; cursor: zoom-in; }}
  tr.flash {{ outline: 2px solid #2563eb; background: #eff6ff !important; }}
</style>
</head>
<body>
<div class="wrap">
  <div class="header">
    <div style="display:flex;align-items:center;gap:14px">
      <img src="/logo.png" alt="DRISHTI" style="height:52px;width:auto" />
      <div>
        <h2 style="margin:0;font-size:21px;letter-spacing:-.01em">DRISHTI — NHAI DPR Scrutiny &amp; Validation Workbench</h2>
        <div class="header-sub">Project: <strong style="color:#fff">{title}</strong> <span class="pill-badge">100% Offline • Zero-API • Citation-Verified</span></div>
      </div>
    </div>
    <div class="officer-box">
      Officer: <input id="officerName" value="NHAI Appraisal Officer" />
    </div>
  </div>
  <div class="cards">
    <div class="card"><span class="card-lbl">Total Findings</span><b>{tot}</b></div>
    <div class="card" style="border-top:4px solid #dc2626"><span class="card-lbl">Critical</span><b style="color:#dc2626">{crit}</b></div>
    <div class="card" style="border-top:4px solid #d97706"><span class="card-lbl">Major</span><b style="color:#d97706">{maj}</b></div>
    <div class="card" style="border-top:4px solid #2563eb"><span class="card-lbl">Minor</span><b style="color:#2563eb">{min}</b></div>
    <div class="card" style="border-top:4px solid #64748b"><span class="card-lbl">Advisory</span><b style="color:#64748b">{adv}</b></div>
  </div>
  {strip_section}
  <div class="toolbar">
    <div class="filters" id="sevFilters">
      <span>Filter:</span>
      <button class="active" onclick="filterSev('ALL', this)">All ({tot})</button>
      <button onclick="filterSev('Critical', this)">Critical ({crit})</button>
      <button onclick="filterSev('Major', this)">Major ({maj})</button>
      <button onclick="filterSev('Minor', this)">Minor ({min})</button>
      <button onclick="filterSev('Advisory', this)">Advisory ({adv})</button>
    </div>
    <input id="searchBox" class="search-input" type="text" placeholder="Search chainage, clause, finding..." oninput="applyFilters()" />
  </div>
  <div class="table-wrap">
  <table>
    <thead>
      <tr><th>Severity</th><th>Observation</th><th>Extracted</th><th>Expected / Rule</th><th>Code Clause</th><th>Source Evidence</th><th>Suggested Action</th><th>Officer Review</th></tr>
    </thead>
    <tbody id="obsBody">
      {rows_html}
    </tbody>
  </table>
  </div>
</div>
<script>
var activeSev = 'ALL';
function filterSev(s, btn) {{
  activeSev = s;
  if (btn) {{
    var btns = document.querySelectorAll('#sevFilters button');
    for (var i = 0; i < btns.length; i++) btns[i].className = '';
    btn.className = 'active';
  }}
  applyFilters();
}}
function applyFilters() {{
  var q = (document.getElementById('searchBox') ? document.getElementById('searchBox').value : '').toLowerCase();
  var rows = document.querySelectorAll('#obsBody tr');
  for (var i = 0; i < rows.length; i++) {{
    var sevOk = (activeSev === 'ALL' || rows[i].getAttribute('data-sev') === activeSev);
    var txtOk = (!q || rows[i].textContent.toLowerCase().indexOf(q) !== -1);
    rows[i].style.display = (sevOk && txtOk) ? '' : 'none';
  }}
}}
function focusObs(id) {{
  filterSev('ALL', document.querySelector('#sevFilters button'));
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
*{{box-sizing:border-box}}
body{{font-family:"Segoe UI",-apple-system,BlinkMacSystemFont,Roboto,Arial,sans-serif;background:radial-gradient(circle at 50% 0%,#132a4e 0%,#090f1d 65%,#050914 100%);color:#e2e8f0;margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;padding:28px 18px}}
.shell{{width:100%;max-width:860px;background:rgba(15,23,42,.88);border:1px solid rgba(148,163,184,.18);border-radius:16px;padding:28px 30px;box-shadow:0 24px 60px rgba(0,0,0,.55),inset 0 1px 0 rgba(255,255,255,.06)}}
.top{{display:flex;align-items:center;justify-content:space-between;gap:16px;flex-wrap:wrap;padding-bottom:20px;border-bottom:1px solid rgba(148,163,184,.14)}}
.brand{{display:flex;align-items:center;gap:14px}}
.brand img{{height:50px;width:auto;filter:drop-shadow(0 2px 10px rgba(56,189,248,.25))}}
h1{{margin:0;font-size:21px;font-weight:700;color:#f8fafc;letter-spacing:-.01em}}
.sub{{color:#94a3b8;font-size:13px;margin-top:3px}}
.pill{{display:inline-flex;align-items:center;gap:7px;background:rgba(16,185,129,.12);border:1px solid rgba(16,185,129,.3);color:#34d399;padding:6px 12px;border-radius:999px;font-size:12px;font-weight:600}}
.dot{{width:8px;height:8px;border-radius:50%;background:#34d399;animation:pulse 1.5s infinite}}
@keyframes pulse{{0%,100%{{opacity:1;transform:scale(1)}}50%{{opacity:.45;transform:scale(.82)}}}}
.steps{{display:grid;grid-template-columns:repeat(6,1fr);gap:8px;margin:20px 0 18px}}
@media(max-width:720px){{.steps{{grid-template-columns:repeat(3,1fr)}}}}
.step{{background:rgba(30,41,59,.65);border:1px solid rgba(148,163,184,.14);border-radius:10px;padding:10px 8px;text-align:center;font-size:11px;font-weight:600;color:#64748b;transition:all .25s ease}}
.step .num{{display:block;font-size:10px;margin-bottom:3px;opacity:.8}}
.step.done{{background:rgba(16,185,129,.1);border-color:rgba(16,185,129,.35);color:#6ee7b7}}
.step.active{{background:rgba(37,99,235,.18);border-color:rgba(56,189,248,.55);color:#f8fafc;box-shadow:0 0 18px rgba(56,189,248,.18)}}
.progress-head{{display:flex;justify-content:space-between;align-items:baseline;margin-bottom:8px}}
.stage-txt{{font-size:15px;font-weight:700;color:#38bdf8}}
.pct-txt{{font-size:22px;font-weight:800;color:#f8fafc;font-variant-numeric:tabular-nums}}
.bar-bg{{height:14px;background:#020617;border-radius:999px;overflow:hidden;border:1px solid rgba(148,163,184,.2);position:relative}}
.bar-fill{{height:100%;width:5%;background:linear-gradient(90deg,#2563eb,#06b6d4,#38bdf8);border-radius:999px;transition:width .4s cubic-bezier(.4,0,.2,1);box-shadow:0 0 14px rgba(56,189,248,.45)}}
.detail{{margin-top:10px;font-size:13px;color:#cbd5e1;min-height:20px}}
.stats{{display:grid;grid-template-columns:repeat(3,1fr);gap:10px;margin:18px 0 14px}}
.stat{{background:rgba(2,6,23,.55);border:1px solid rgba(148,163,184,.12);border-radius:10px;padding:10px 14px}}
.stat-k{{font-size:11px;color:#64748b;text-transform:uppercase;letter-spacing:.04em;font-weight:600}}
.stat-v{{font-size:16px;font-weight:700;color:#f1f5f9;margin-top:2px;font-variant-numeric:tabular-nums}}
.log-head{{font-size:11px;font-weight:700;color:#64748b;text-transform:uppercase;letter-spacing:.05em;margin-bottom:6px}}
.logs{{background:#020617;border:1px solid rgba(148,163,184,.14);border-radius:10px;padding:12px 14px;height:210px;overflow-y:auto;font-family:Consolas,monospace;font-size:12px;line-height:1.55;color:#94a3b8;white-space:pre-wrap}}
</style></head><body>
<div class="shell">
  <div class="top">
    <div class="brand">
      <img src="/logo.png" alt="DRISHTI" />
      <div>
        <h1>DRISHTI — Offline DPR Review &amp; Validation</h1>
        <div class="sub">{title} • NHAI Hackathon 8.0</div>
      </div>
    </div>
    <div class="pill"><span class="dot"></span>100% Local AI • Zero-API</div>
  </div>
  <div class="steps" id="steps">
    <div class="step active" data-min="0"><span class="num">STEP 1</span>Models</div>
    <div class="step" data-min="15"><span class="num">STEP 2</span>Ingestion</div>
    <div class="step" data-min="60"><span class="num">STEP 3</span>Vision OCR</div>
    <div class="step" data-min="70"><span class="num">STEP 4</span>Rules</div>
    <div class="step" data-min="80"><span class="num">STEP 5</span>Local AI</div>
    <div class="step" data-min="95"><span class="num">STEP 6</span>Export</div>
  </div>
  <div class="progress-head">
    <span class="stage-txt" id="stage">Initializing...</span>
    <span class="pct-txt" id="pct">0%</span>
  </div>
  <div class="bar-bg"><div class="bar-fill" id="bar"></div></div>
  <div class="detail" id="detail">Starting local verification pipeline...</div>
  <div class="stats">
    <div class="stat"><div class="stat-k">Elapsed Time</div><div class="stat-v" id="elapsed">00:00</div></div>
    <div class="stat"><div class="stat-k">Current Phase</div><div class="stat-v" id="phaseStat">Models</div></div>
    <div class="stat"><div class="stat-k">Runtime Mode</div><div class="stat-v">Pure-Rust + ONNX/GGUF</div></div>
  </div>
  <div class="log-head">Live Pipeline Telemetry</div>
  <div class="logs" id="logs">Waiting for pipeline events...</div>
</div>
<script>
var t0 = Date.now();
setInterval(function(){{
  var s = Math.floor((Date.now() - t0) / 1000);
  var m = String(Math.floor(s / 60)).padStart(2, '0');
  var r = String(s % 60).padStart(2, '0');
  document.getElementById('elapsed').textContent = m + ':' + r;
}}, 1000);
function updateSteps(pct){{
  var els = document.querySelectorAll('#steps .step');
  var activeIdx = 0;
  for(var i = 0; i < els.length; i++){{
    var thr = parseInt(els[i].getAttribute('data-min'), 10);
    if(pct >= thr) activeIdx = i;
  }}
  for(var j = 0; j < els.length; j++){{
    els[j].className = 'step' + (pct >= 100 || j < activeIdx ? ' done' : (j === activeIdx ? ' active' : ''));
  }}
}}
function poll(){{
  var xhr = new XMLHttpRequest();
  xhr.open('GET', '/api/progress?t=' + Date.now(), true);
  xhr.onreadystatechange = function(){{
    if(xhr.readyState === 4 && xhr.status === 200){{
      try{{
        var d = JSON.parse(xhr.responseText);
        document.getElementById('bar').style.width = Math.max(4, d.percent) + '%';
        document.getElementById('pct').textContent = d.percent + '%';
        document.getElementById('stage').textContent = d.stage;
        document.getElementById('phaseStat').textContent = d.stage;
        document.getElementById('detail').textContent = d.error ? ('Error: ' + d.error) : d.detail;
        updateSteps(d.percent);
        var lg = document.getElementById('logs');
        if(d.logs && d.logs.length){{ lg.textContent = d.logs.join('\n'); lg.scrollTop = lg.scrollHeight; }}
        if(d.done){{ setTimeout(function(){{ window.location.reload(); }}, 450); return; }}
      }}catch(e){{}}
    }}
    if(xhr.readyState === 4) setTimeout(poll, 700);
  }};
  xhr.send();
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
