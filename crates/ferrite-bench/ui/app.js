(() => {
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;

  // Official Ferrite Xeon 8358 (12 vCPU, --release, lto="fat") reference baselines
  const PRESETS = {
    quick10:    { label: "50 Superflat · 빠른 점검", bots: 50, worldMode: "superflat", serverView: 2, clientView: 6, walkSecs: 8, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false, ref: null },
    quick100:   { label: "100 Superflat",        bots: 100,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 0.51,  p99: 0.76,  rss: 128.3 } },
    std400:     { label: "400 Superflat",        bots: 400,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 1.96,  p99: 10.34, rss: 288.1 } },
    fix400v6:   { label: "400 Fixture · View 6", bots: 400,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 11.21, p99: 32.62, rss: 558.5 } },
    fix800v6:   { label: "800 Fixture · View 6", bots: 800,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 16.31, p99: 36.54, rss: 1014.6 } },
    fix800v10:  { label: "800 Fixture · View 10",bots: 800,  worldMode: "fixture",   serverView: 10, clientView: 10, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 46.43, p99: 81.02, rss: 1077.1 } },
    fix1000v2:  { label: "1,000 Fixture · View 2",bots: 1000,worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 8.71,  p99: 28.78, rss: 922.8 } },
    storm800:   { label: "800 Join Storm (1ms)", bots: 800,  worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 7.65,  p99: 26.95, rss: 857.5 } },
    fix200v16:  { label: "200 Fixture · View 16",bots: 200,  worldMode: "fixture",   serverView: 16, clientView: 16, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 25.23, p99: 44.70, rss: 546.1 } },
  };

  const I18N = {
    ko: {
      idle: "대기중", running: "실행중", done: "완료", error: "오류",
      tabBench: "벤치마크", tabConsole: "콘솔", tabHistory: "기록",
      modeBasic: "기본 벤치", modeDetailed: "상세 벤치",
      btnRun: "실행", btnStop: "중지",
      tickBudget: "틱 예산 (50 ms / 20 TPS)",
      kpiAvgMspt: "평균 MSPT", kpiP99Mspt: "p99 MSPT", kpiRss: "피크 메모리 (RSS)", kpiJoin: "접속 지연 (p50 / p99)",
      officialTitle: "공식 기록 대비 성능 비교", cmpAvg: "평균 MSPT", cmpP99: "p99 MSPT", cmpRss: "피크 RSS",
      presetsTitle: "벤치마크 프리셋", presetsHint: "프리셋 선택 후 상단 실행 버튼을 누르세요",
      paramsTitle: "상세 파라미터 설정", profilerTitle: "프로파일러 상세 (상위 틱 구간)",
      historyTitle: "실행 기록", copyJson: "JSON 복사", exportJson: "JSON 저장",
    },
    en: {
      idle: "Idle", running: "Running", done: "Done", error: "Error",
      tabBench: "Benchmark", tabConsole: "Console", tabHistory: "History",
      modeBasic: "Basic", modeDetailed: "Detailed",
      btnRun: "Run", btnStop: "Stop",
      tickBudget: "Tick Budget (50 ms / 20 TPS)",
      kpiAvgMspt: "Avg MSPT", kpiP99Mspt: "p99 MSPT", kpiRss: "Peak RSS", kpiJoin: "Join Latency (p50 / p99)",
      officialTitle: "vs Official Ferrite Baseline", cmpAvg: "Avg MSPT", cmpP99: "p99 MSPT", cmpRss: "Peak RSS",
      presetsTitle: "Benchmark Presets", presetsHint: "Select a preset and click Run",
      paramsTitle: "Detailed Parameters", profilerTitle: "Profiler Breakdown (Top Tick Stages)",
      historyTitle: "Run History", copyJson: "Copy JSON", exportJson: "Export JSON",
    },
  };

  let lang = "ko";
  let activePresetKey = "quick100";
  let running = false;
  let startTime = 0;
  let timerId = null;
  let autoScroll = true;
  let logLines = [];
  let currentRun = null;
  let profilerStages = [];
  const HISTORY_KEY = "ferrite-bench-history-v1";
  let history = [];
  try {
    history = JSON.parse(localStorage.getItem(HISTORY_KEY) || "[]");
    if (!Array.isArray(history)) history = [];
  } catch (_) {
    history = [];
  }

  const $ = (id) => document.getElementById(id);

  function setPhase(phase) {
    document.body.dataset.phase = phase;
    $("statusLabel").textContent = I18N[lang][phase] || phase;
    $("runButton").disabled = phase === "running";
    $("stopButton").disabled = phase !== "running";
  }

  function setMode(mode) {
    document.body.dataset.mode = mode;
    document.querySelectorAll(".mode-btn").forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
    // If switching back to basic while a detailed-only preset is active, fall back to quick100
    if (mode === "basic" && !["quick10", "quick100", "std400", "fix400v6", "fix800v6"].includes(activePresetKey)) {
      applyPreset("quick100");
    }
  }

  function formatElapsed(ms) {
    const s = Math.floor(ms / 1000);
    const m = Math.floor(s / 60);
    return `${String(m).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  }

  function updateNavIndicator() {
    const active = document.querySelector(".dock-tab.active");
    const ind = $("navIndicator");
    if (active && ind) {
      ind.style.width = `${active.offsetWidth}px`;
      ind.style.transform = `translateX(${active.offsetLeft - 3}px)`;
    }
  }

  function switchView(view) {
    document.body.dataset.view = view;
    document.querySelectorAll(".dock-tab").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
    document.querySelectorAll(".view").forEach((v) => v.classList.toggle("active", v.id === `view${view[0].toUpperCase()}${view.slice(1)}`));
    updateNavIndicator();
  }

  function setCompareMetric(barMineId, barRefId, valMineId, valRefId, deltaId, mine, ref, unit) {
    const refText = ref != null ? `${ref.toFixed(unit === "MiB" ? 0 : 2)} ${unit}` : "—";
    $(valRefId).textContent = refText;
    if (mine == null || ref == null) {
      $(valMineId).textContent = mine != null ? `${mine.toFixed(unit === "MiB" ? 0 : 2)} ${unit}` : "—";
      $(barMineId).style.width = "0%";
      $(barRefId).style.width = ref != null ? "60%" : "0%";
      $(deltaId).textContent = "—";
      $(deltaId).className = "compare-delta";
      return null;
    }
    const maxV = Math.max(mine, ref, 0.01);
    $(barMineId).style.width = `${Math.max(4, (mine / maxV) * 100).toFixed(1)}%`;
    $(barRefId).style.width = `${Math.max(4, (ref / maxV) * 100).toFixed(1)}%`;
    $(valMineId).textContent = `${mine.toFixed(unit === "MiB" ? 0 : 2)} ${unit}`;
    const pct = ((mine - ref) / ref) * 100;
    const faster = mine <= ref;
    const ratio = ref / Math.max(mine, 0.001);
    $(deltaId).textContent = `${pct >= 0 ? "+" : ""}${pct.toFixed(1)}% (${ratio.toFixed(2)}×)`;
    $(deltaId).className = `compare-delta ${faster ? "faster" : "slower"}`;
    return { pct, ratio, faster };
  }

  function refreshComparison(run) {
    const preset = PRESETS[activePresetKey];
    const ref = run?.ref || preset?.ref || null;
    const label = run?.presetLabel || preset?.label || "Custom";
    $("officialRefLabel").textContent = `기준: ${label} · Ferrite 공식 (Xeon 8358 12vCPU)`;
    const avgCmp = setCompareMetric("barMineAvg", "barRefAvg", "valMineAvg", "valRefAvg", "cmpAvgDelta", run?.avgMspt, ref?.avg, "ms");
    setCompareMetric("barMineP99", "barRefP99", "valMineP99", "valRefP99", "cmpP99Delta", run?.p99Mspt, ref?.p99, "ms");
    setCompareMetric("barMineRss", "barRefRss", "valMineRss", "valRefRss", "cmpRssDelta", run?.rssMb, ref?.rss, "MiB");

    const badge = $("officialBadge");
    if (!avgCmp) {
      badge.textContent = lang === "ko" ? "벤치 실행 후 자동 비교" : "Run to compare";
      badge.className = "compare-badge neutral";
    } else if (avgCmp.faster) {
      badge.textContent = lang === "ko"
        ? `공식 기록 대비 ${avgCmp.ratio.toFixed(2)}× 빠름 (${avgCmp.pct.toFixed(1)}%)`
        : `${avgCmp.ratio.toFixed(2)}× faster than official (${avgCmp.pct.toFixed(1)}%)`;
      badge.className = "compare-badge faster";
      if (run) run.officialDelta = `${avgCmp.ratio.toFixed(2)}× (${avgCmp.pct.toFixed(1)}%)`;
    } else {
      badge.textContent = lang === "ko"
        ? `공식 기록 대비 ${avgCmp.ratio.toFixed(2)}× (+${avgCmp.pct.toFixed(1)}%)`
        : `${avgCmp.ratio.toFixed(2)}× vs official (+${avgCmp.pct.toFixed(1)}%)`;
      badge.className = "compare-badge slower";
      if (run) run.officialDelta = `${avgCmp.ratio.toFixed(2)}× (+${avgCmp.pct.toFixed(1)}%)`;
    }
  }

  function estimatedSeconds(p) {
    // Join storm + 3 s idle probes + walk. Two-world runs pay the walk twice.
    const worlds = p.worldMode === "both" ? 2 : 1;
    return Math.round(3 + worlds * (p.walkSecs + 8));
  }

  function updateEta() {
    const p = {
      worldMode: $("inpWorld").value,
      walkSecs: Number($("inpWalkSecs").value) || 30,
    };
    $("etaValue").textContent = `~${estimatedSeconds(p)}s`;
  }

  function applyPreset(key) {
    const p = PRESETS[key];
    if (!p) return;
    activePresetKey = key;
    $("inpBots").value = p.bots;
    $("inpWorld").value = p.worldMode;
    $("inpServerView").value = p.serverView;
    $("inpClientView").value = p.clientView;
    $("inpWalkSecs").value = p.walkSecs;
    $("inpStagger").value = p.staggerMs;
    $("inpQueueMb").value = p.sendQueueMb;
    $("inpStill").checked = p.still;
    $("inpForceload").checked = p.forceload;
    document.querySelectorAll(".preset-card").forEach((c) => c.classList.toggle("active", c.dataset.preset === key));
    updateEta();
    refreshComparison(null);
  }

  function renderLogs() {
    const q = $("logSearchInput").value.trim().toLowerCase();
    const vp = $("logViewport");
    const filtered = q ? logLines.filter((l) => l.toLowerCase().includes(q)) : logLines;
    vp.textContent = filtered.join("\n");
    if (autoScroll) vp.scrollTop = vp.scrollHeight;
  }

  function renderProfiler() {
    const el = $("profilerList");
    if (!profilerStages.length) return;
    const top = [...profilerStages].sort((a, b) => b.ms - a.ms).slice(0, 7);
    const maxMs = Math.max(...top.map((s) => s.ms), 0.01);
    el.innerHTML = top.map((s) => `
      <div class="prof-row">
        <span class="prof-name" title="${s.name}">${s.name}</span>
        <div class="prof-track"><div class="prof-fill" style="width:${((s.ms / maxMs) * 100).toFixed(1)}%"></div></div>
        <span class="prof-val">${s.ms.toFixed(1)} ms</span>
      </div>
    `).join("");
  }

  function updateBudget(mspt) {
    const pct = Math.min(100, (mspt / 50.0) * 100);
    const fill = $("budgetFill");
    fill.style.width = `${pct.toFixed(1)}%`;
    fill.style.background = mspt <= 35 ? "var(--ok)" : mspt <= 50 ? "var(--warn)" : "var(--err)";
    $("budgetText").textContent = `${mspt.toFixed(2)} ms (${pct.toFixed(0)}%)`;
  }

  function parseMetrics(line) {
    if (!currentRun) return;
    let m;
    if ((m = line.match(/workload:\s*bots=(\d+),\s*joined=(\d+)\/(\d+),\s*walked_to_deadline=(\d+)\/(\d+)/))) {
      currentRun.walked = `${m[4]}/${m[5]}`;
      $("kpiWalked").textContent = `완주 ${currentRun.walked}`;
    }
    if ((m = line.match(/bot join time:.*p50=([\d.]+)\s*ms.*p99=([\d.]+)\s*ms/))) {
      currentRun.joinP50 = Number(m[1]);
      currentRun.joinP99 = Number(m[2]);
      $("kpiJoin").textContent = `${currentRun.joinP50.toFixed(1)} / ${currentRun.joinP99.toFixed(1)} ms`;
    }
    if ((m = line.match(/mspt distribution:.*max=([\d.]+)/))) {
      currentRun.maxMspt = Number(m[1]);
      $("kpiMaxMspt").textContent = `max ${currentRun.maxMspt.toFixed(2)} ms`;
    }
    if ((m = line.match(/throughput:.*=\s*([\d.]+)\s*MiB\/s total/))) {
      currentRun.throughput = Number(m[1]);
      $("throughputChip").textContent = `처리량: ${currentRun.throughput.toFixed(2)} MiB/s`;
    }
    if ((m = line.match(/bots=(\d+),\s*avg_mspt=([\d.]+),\s*p99_mspt=([\d.]+),\s*rss_mb=([\d.]+),\s*cpu_percent=([\d.]+)/))) {
      currentRun.avgMspt = Number(m[2]);
      currentRun.p99Mspt = Number(m[3]);
      currentRun.rssMb = Number(m[4]);
      currentRun.cpuPct = Number(m[5]);
      $("kpiAvgMspt").textContent = `${currentRun.avgMspt.toFixed(2)} ms`;
      $("kpiP99Mspt").textContent = `${currentRun.p99Mspt.toFixed(2)} ms`;
      $("kpiRss").textContent = `${currentRun.rssMb.toFixed(1)} MiB`;
      $("kpiCpu").textContent = `CPU ${currentRun.cpuPct.toFixed(1)}%`;
      const tps = Math.min(20.0, 1000.0 / Math.max(50.0, currentRun.avgMspt));
      $("kpiTps").textContent = `${tps.toFixed(1)} TPS`;
      updateBudget(currentRun.avgMspt);
      refreshComparison(currentRun);
    }
    if ((m = line.match(/Timings for all regions.*,\s*([\d.]+)\s*ms scoped/))) {
      $("profilerTotal").textContent = `총 ${Number(m[1]).toFixed(1)} ms scoped`;
      profilerStages = [];
    }
    if ((m = line.match(/^\s{2}((?:region-tick|global-tick|region-fluids)\/[\w-]+)\s+([\d.]+)\s*ms/))) {
      profilerStages.push({ name: m[1], ms: Number(m[2]) });
      renderProfiler();
    }
  }

  function persistHistory() {
    try {
      localStorage.setItem(HISTORY_KEY, JSON.stringify(history.slice(0, 50)));
    } catch (_) {}
  }

  function renderHistory() {
    const body = $("historyBody");
    if (!history.length) return;
    body.innerHTML = history.map((h) => `
      <tr>
        <td>${h.time}</td>
        <td>${h.label}</td>
        <td>${h.avgMspt != null ? h.avgMspt.toFixed(2) + " ms" : "—"}</td>
        <td>${h.p99Mspt != null ? h.p99Mspt.toFixed(2) + " ms" : "—"}</td>
        <td>${h.officialDelta || "—"}</td>
        <td>${h.rssMb != null ? h.rssMb.toFixed(1) + " MiB" : "—"}</td>
        <td>${h.walked || "—"}</td>
      </tr>
    `).join("");
  }

  async function startRun() {
    if (running || !invoke) return;
    const config = {
      bots: Number($("inpBots").value) || 100,
      worldMode: $("inpWorld").value,
      serverView: Number($("inpServerView").value) || 2,
      clientView: Number($("inpClientView").value) || 10,
      walkSecs: Number($("inpWalkSecs").value) || 30,
      staggerMs: Number($("inpStagger").value) || 2,
      sendQueueMb: Number($("inpQueueMb").value) || 16,
      still: $("inpStill").checked,
      forceloadCycles: $("inpForceload").checked ? 10 : null,
      externalAddr: $("inpExternal").value.trim() || null,
    };
    const preset = PRESETS[activePresetKey];
    const matchesPreset = preset
      && preset.bots === config.bots
      && preset.worldMode === config.worldMode
      && preset.serverView === config.serverView;
    currentRun = {
      time: new Date().toLocaleTimeString(),
      label: `${config.bots}b · ${config.worldMode} · v${config.serverView}`,
      presetLabel: matchesPreset ? preset.label : "Custom",
      ref: matchesPreset ? preset.ref : null,
      avgMspt: null, p99Mspt: null, rssMb: null, cpuPct: null, walked: null, officialDelta: null,
    };
    profilerStages = [];
    logLines = [`[Ferrite Bench] Starting: ${currentRun.label} (walk=${config.walkSecs}s, stagger=${config.staggerMs}ms, queue=${config.sendQueueMb}MiB)`];
    renderLogs();
    refreshComparison(currentRun);
    running = true;
    startTime = Date.now();
    setPhase("running");
    clearInterval(timerId);
    timerId = setInterval(() => {
      $("elapsedTime").textContent = formatElapsed(Date.now() - startTime);
    }, 250);
    try {
      await invoke("start_bench", { config });
    } catch (err) {
      running = false;
      clearInterval(timerId);
      setPhase("error");
      logLines.push(`[ERROR] ${err}`);
      renderLogs();
    }
  }

  async function stopRun() {
    if (!invoke) return;
    await invoke("stop_bench").catch(() => {});
  }

  function applyLang(next) {
    lang = next;
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.dataset.i18n;
      if (I18N[lang][k]) el.textContent = I18N[lang][k];
    });
    setPhase(document.body.dataset.phase || "idle");
    refreshComparison(currentRun);
    updateNavIndicator();
  }

  document.querySelectorAll(".dock-tab").forEach((b) => b.addEventListener("click", () => switchView(b.dataset.view)));
  document.querySelectorAll(".mode-btn").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode)));
  document.querySelectorAll(".preset-card").forEach((c) => c.addEventListener("click", () => applyPreset(c.dataset.preset)));
  $("runButton").addEventListener("click", startRun);
  $("stopButton").addEventListener("click", stopRun);
  $("langSelect").addEventListener("change", (e) => applyLang(e.target.value));
  $("themeButton").addEventListener("click", () => {
    document.body.dataset.theme = document.body.dataset.theme === "dark" ? "light" : "dark";
  });
  $("minimizeButton").addEventListener("click", () => invoke?.("window_minimize"));
  $("maximizeButton").addEventListener("click", () => invoke?.("window_toggle_maximize"));
  $("closeButton").addEventListener("click", () => invoke?.("window_close"));
  $("logSearchInput").addEventListener("input", renderLogs);
  $("autoScrollButton").addEventListener("click", () => {
    autoScroll = !autoScroll;
    $("autoScrollButton").classList.toggle("active", autoScroll);
  });
  $("copyLogButton").addEventListener("click", () => navigator.clipboard?.writeText(logLines.join("\n")));
  $("clearLogButton").addEventListener("click", () => { logLines = []; renderLogs(); });
  $("copyJsonButton").addEventListener("click", () => navigator.clipboard?.writeText(JSON.stringify(history, null, 2)));
  $("exportJsonButton").addEventListener("click", () => {
    const blob = new Blob([JSON.stringify(history, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `ferrite-bench-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
  ["inpWalkSecs", "inpWorld"].forEach((id) => $(id).addEventListener("input", updateEta));
  document.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      startRun();
    }
    if (event.key === "Escape" && running) stopRun();
  });

  window.addEventListener("resize", updateNavIndicator);
  renderHistory();
  applyPreset("quick100");
  updateNavIndicator();

  if (invoke) {
    invoke("bench_info").then((info) => {
      $("verValue").textContent = info.version;
      $("protoValue").textContent = `#${info.protocol}`;
      $("cpuCountValue").textContent = `${info.cpus} Threads`;
      $("dataStatusValue").textContent = info.hasVanillaData ? (info.hasFixtureWorld ? "26.3 + Fixture" : "26.3 Ready") : "자동 추출 대기";
      if (!info.hasFixtureWorld) {
        $("presetHint").textContent = "Fixture 월드 없음 · Superflat 프리셋을 사용하세요 (BOTS_FIXTURE_WORLD로 지정 가능)";
        document.querySelectorAll(".preset-card").forEach((card) => {
          if (PRESETS[card.dataset.preset]?.worldMode !== "superflat") card.disabled = true;
        });
      }
    }).catch(() => {});
  }

  if (listen) {
    listen("bench-log", (ev) => {
      const line = String(ev.payload ?? "");
      logLines.push(line);
      if (logLines.length > 5000) logLines.shift();
      parseMetrics(line);
      renderLogs();
    });
    listen("bench-done", (ev) => {
      running = false;
      clearInterval(timerId);
      const { ok, stopped } = ev.payload || {};
      setPhase(stopped ? "idle" : ok ? "done" : "error");
      if (currentRun && currentRun.avgMspt != null) {
        history.unshift(currentRun);
        history = history.slice(0, 50);
        persistHistory();
        renderHistory();
      }
      logLines.push(`[Ferrite Bench] Finished (ok=${ok}, stopped=${stopped})`);
      renderLogs();
    });
  }
})();
