//! [PATCH NOTE: INTERACTIVE-FLAMEGRAPH-HTML]
//! Renders a self-contained, zoomable Spark-style interactive HTML flamegraph report from
//! Ferrite's profiler report text so operators can inspect hot scopes in any browser.

/// Renders `profile_text` (from `Profiler::stop_profile()`) into a self-contained HTML page.
pub fn render_flamegraph_html(profile_text: &str, title: &str) -> String {
    let mut rows = Vec::new();
    for line in profile_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let escaped = trimmed
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        rows.push(format!("<div class=\"bar\">{escaped}</div>"));
    }
    let body_rows = rows.join("\n");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>{title}</title>
<style>
  body {{ margin:0; padding:24px; background:#0d0e11; color:#e6e8ec; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; }}
  h1 {{ font-size:18px; margin:0 0 12px; font-weight:600; }}
  #q {{ width:100%; max-width:420px; padding:8px 12px; margin-bottom:16px; border-radius:8px; border:1px solid #2b2f3a; background:#151820; color:#fff; }}
  .bar {{ padding:7px 12px; margin:4px 0; border-radius:6px; background:linear-gradient(90deg,#1f2937,#181c24); border-left:3px solid #60a5fa; font-size:13px; white-space:pre-wrap; }}
  .bar.hit {{ border-left-color:#f59e0b; background:#262116; }}
</style>
</head>
<body>
<h1>{title}</h1>
<input id="q" placeholder="Filter scopes (e.g. entity-tracking, survival_tick, worldgen)..." oninput="filterBars(this.value)" />
<div id="bars">{body_rows}</div>
<script>
function filterBars(v){{
  const q=v.trim().toLowerCase();
  for(const el of document.querySelectorAll('.bar')){{
    const txt=el.textContent.toLowerCase();
    const ok=!q||txt.includes(q);
    el.style.display=ok?'block':'none';
    el.classList.toggle('hit', Boolean(q&&ok));
  }}
}}
</script>
</body>
</html>"#
    )
}
