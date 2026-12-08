// Live performance dashboard + advanced ferrite.toml editor. Independent of app.js; it only
// listens for the `ferrite-view` event and the Rust `server-dashboard` event (1 Hz).
(() => {
  const $ = (s) => document.querySelector(s);
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke ?? (async () => null);
  const listen = tauri?.event?.listen ?? (async () => () => {});

  const HISTORY = 120; // seconds of history kept per chart
  const series = { tps: [], avg: [], p95: [], p99: [], rx: [], tx: [], cps: [], gen: [] };
  let prev = null;

  const push = (arr, v) => {
    const n = Number(v);
    if (!Number.isFinite(n)) return;
    arr.push(n);
    if (arr.length > HISTORY) arr.shift();
  };
  const css = (name, fallback) =>
    getComputedStyle(document.body).getPropertyValue(name).trim() || fallback;

  function fmtBytes(n) {
    const u = ['B', 'KB', 'MB', 'GB', 'TB'];
    let value = Number(n);
    if (!Number.isFinite(value) || value < 0) value = 0;
    let i = 0;
    while (value >= 1024 && i < u.length - 1) { value /= 1024; i += 1; }
    return `${value.toFixed(i === 0 ? 0 : 1)} ${u[i]}`;
  }

  function fmtDuration(sec) {
    const total = Math.max(0, Math.floor(Number(sec) || 0));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }

  const escapeHtml = (value) => String(value).replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));

  function renderStages(d) {
    const list = $('#stageList');
    if (!list) return;
    const rows = Array.isArray(d?.stageRows) ? d.stageRows.slice(0, 10) : [];
    if (!rows.length) {
      list.innerHTML = '<div class="stage-empty">서버를 시작하면 틱 단계가 표시됩니다.</div>';
      return;
    }
    const max = Math.max(...rows.map((r) => Number(r.selfMs) || 0), 0.01);
    list.innerHTML = rows.map((r) => {
      const ms = Number(r.selfMs) || 0;
      const calls = Number(r.calls) || 0;
      return `<div class="stage-row">
        <span class="stage-name" title="${escapeHtml(r.name)}">${escapeHtml(r.name)}</span>
        <div class="stage-track"><div class="stage-fill" style="width:${Math.max(2, (ms / max) * 100).toFixed(1)}%"></div></div>
        <span class="stage-val">${ms.toFixed(1)} ms</span>
        <span class="stage-calls">${calls.toLocaleString()} calls</span>
      </div>`;
    }).join('');
  }

  function drawChart(canvas, lines, opts = {}) {
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const w = canvas.clientWidth || 560, h = canvas.clientHeight || 170;
    const pixelWidth = Math.round(w * dpr), pixelHeight = Math.round(h * dpr);
    // A height-only resize (dock/window layout change) used to keep the old backing
    // store and stretch the chart vertically.
    if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
    }
    const g = canvas.getContext('2d');
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const padL = 36, padB = 16, padT = 6, padR = 6;
    const pw = w - padL - padR, ph = h - padT - padB;
    let max = opts.fixedMax ?? 0;
    if (!opts.fixedMax) {
      for (const l of lines) for (const v of l.data) max = Math.max(max, v);
      max = Math.max(max * 1.15, opts.minMax ?? 1);
    }
    const grid = css('--glass-border', 'rgba(255,255,255,.12)');
    const ink = css('--ink-3', '#888');
    g.font = '10px ui-monospace, monospace';
    g.fillStyle = ink; g.strokeStyle = grid; g.lineWidth = 1;
    for (let i = 0; i <= 4; i += 1) {
      const y = padT + (ph * i) / 4;
      g.beginPath(); g.moveTo(padL, y); g.lineTo(w - padR, y); g.stroke();
      g.fillText((max * (1 - i / 4)).toFixed(max >= 100 ? 0 : 1), 2, y + 3);
    }
    for (const l of lines) {
      if (l.data.length < 2) continue;
      g.beginPath();
      l.data.forEach((v, i) => {
        const x = padL + (pw * i) / (HISTORY - 1) + pw * (1 - l.data.length / HISTORY) * 0 + (HISTORY - l.data.length) * (pw / (HISTORY - 1));
        const y = padT + ph - (Math.min(v, max) / max) * ph;
        if (i === 0) g.moveTo(x, y); else g.lineTo(x, y);
      });
      g.strokeStyle = l.color; g.lineWidth = 1.8; g.stroke();
      if (l.fill) {
        const lastX = padL + pw, firstX = padL + (HISTORY - l.data.length) * (pw / (HISTORY - 1));
        g.lineTo(lastX, padT + ph); g.lineTo(firstX, padT + ph); g.closePath();
        g.fillStyle = l.fill; g.fill();
      }
    }
  }

  const ok = () => css('--ok', '#22c55e');
  const warn = () => css('--warn', '#f59e0b');
  const bad = '#ef4444', blue = '#60a5fa';

  function render() {
    drawChart($('#chartTps'), [{ data: series.tps, color: ok(), fill: 'rgba(34,197,94,.12)' }], { fixedMax: 20, minMax: 20 });
    drawChart($('#chartMspt'), [
      { data: series.avg, color: ok() }, { data: series.p95, color: warn() }, { data: series.p99, color: bad },
    ], { minMax: 50 });
    drawChart($('#chartNet'), [
      { data: series.rx, color: blue, fill: 'rgba(96,165,250,.10)' }, { data: series.tx, color: warn() },
    ], { minMax: 8 });
    drawChart($('#chartGen'), [
      { data: series.cps, color: ok(), fill: 'rgba(34,197,94,.10)' }, { data: series.gen, color: bad },
    ], { minMax: 5 });
  }

  function onDashboard(d) {
    if (!d) return;
    const now = performance.now();
    const dt = prev ? Math.max(0.2, (now - prev.t) / 1000) : 1;
    const rx = prev ? Math.max(0, (d.bytesIn - prev.d.bytesIn) / 1024 / dt) : 0;
    const tx = prev ? Math.max(0, (d.bytesOut - prev.d.bytesOut) / 1024 / dt) : 0;
    const cps = prev ? Math.max(0, (d.chunksGenerated - prev.d.chunksGenerated) / dt) : 0;
    const genAvg = d.chunksGenerated ? d.chunkGenTotalMs / d.chunksGenerated : 0;
    prev = { t: now, d };

    if (d.running) {
      push(series.tps, d.tps5s); push(series.avg, d.msptAvg);
      push(series.p95, d.msptP95); push(series.p99, d.msptP99);
    }
    push(series.rx, rx); push(series.tx, tx); push(series.cps, cps); push(series.gen, d.chunkGenLastMs);

    const set = (id, v) => { const e = $(id); if (e) e.textContent = v; };
    set('#kpiTps', d.running ? d.tps5s.toFixed(1) : '–');
    set('#kpiTpsLong', d.running ? `${d.tps1m.toFixed(1)} / ${d.tps5m.toFixed(1)}` : '–');
    set('#kpiMspt', d.running ? `${d.msptAvg.toFixed(2)} ms` : '–');
    set('#kpiMsptRange', d.running ? `${d.msptP50.toFixed(1)} / ${d.msptMax.toFixed(1)}` : '–');
    set('#kpiP95', d.running ? `${d.msptP95.toFixed(1)} / ${d.msptP99.toFixed(1)}` : '–');
    set('#kpiConns', String(d.connections));
    set('#kpiNetRate', `${Math.round(rx)} / ${Math.round(tx)} KB/s`);
    set('#kpiChunkRate', `${cps.toFixed(1)} 청크/s`);
    set('#kpiRss', d.rssMb > 0 ? `${d.rssMb.toFixed(1)} MB` : '–');
    set('#kpiCpu', d.cpuPct > 0 ? `${d.cpuPct.toFixed(1)}% / ${d.threads || '—'}` : (d.threads ? `— / ${d.threads}` : '–'));
    set('#kpiUptime', d.uptimeSecs ? fmtDuration(d.uptimeSecs) : '–');
    renderStages(d);
    set('#statChunks', d.chunksGenerated.toLocaleString());
    set('#statGenAvg', `${genAvg.toFixed(1)} ms`);
    set('#statGenLast', `${d.chunkGenLastMs.toFixed(1)} ms`);
    set('#statGenMax', `${d.chunkGenMaxMs.toFixed(1)} ms`);
    set('#statBytesIn', fmtBytes(d.bytesIn));
    set('#statBytesOut', fmtBytes(d.bytesOut));
    set('#statAccepted', d.accepted.toLocaleString());
    set('#statDropped', d.dropped.toLocaleString());
    if (document.body.dataset.view === 'dashboard') render();
  }

  listen('server-dashboard', (e) => onDashboard(e.payload)).catch(() => {});
  window.addEventListener('ferrite-server', (e) => {
    if (e.detail !== 'started' && e.detail !== 'stopped') return;
    for (const key of Object.keys(series)) series[key].length = 0;
    prev = null;
    render();
  });
  window.addEventListener('ferrite-view', (e) => { if (e.detail === 'dashboard') requestAnimationFrame(render); });
  window.addEventListener('resize', () => { if (document.body.dataset.view === 'dashboard') render(); });

  // --- Advanced ferrite.toml editor -----------------------------------------------------------
  const editor = $('#configEditor'), status = $('#configStatus');
  const setStatus = (text) => { if (status) status.textContent = text; };

  async function loadConfig() {
    try {
      editor.value = (await invoke('read_config_file')) ?? '';
      setStatus('불러옴');
    } catch (e) { setStatus('불러오기 실패'); }
  }

  async function saveConfig() {
    try {
      await invoke('write_config_file', { text: editor.value });
      setStatus('저장됨 · 다음 시작부터 적용');
    } catch (e) {
      setStatus(String(typeof e === 'string' ? e : e?.message ?? e).slice(0, 80));
    }
  }

  $('#configReload')?.addEventListener('click', loadConfig);
  $('#configSave')?.addEventListener('click', saveConfig);
  editor?.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') { e.preventDefault(); saveConfig(); }
    if (e.key === 'Tab') {
      e.preventDefault();
      const s = editor.selectionStart;
      editor.setRangeText('  ', s, editor.selectionEnd, 'end');
    }
  });
  window.addEventListener('ferrite-view', (e) => { if (e.detail === 'config') loadConfig(); });
})();
