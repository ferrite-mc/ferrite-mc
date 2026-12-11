(() => {
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const listen = tauri?.event?.listen;

  // Override with localStorage.setItem("ferrite-bench-hub", "http://127.0.0.1:8787")
  // when developing against a local hub.
  const HUB_URL = window.__FERRITE_HUB__
    || localStorage.getItem("ferrite-bench-hub")
    || "https://ferrite.yxshadxw.dev";

  // Official Ferrite Xeon 8358 (12 vCPU) v1.2.0 reference baselines.
  const PRESETS = {
    quick10:    { label: "50 Superflat · 빠른 점검", bots: 50, worldMode: "superflat", serverView: 2, clientView: 6, walkSecs: 8, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false, ref: null },
    quick100:   { label: "100 Superflat",        bots: 100,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 0.618, p99: 0.928, rss: 137.8, joinP50: 3.70, joinP99: 13.25, max: 10.576, throughput: 2.18, cpu: 37.5 } },
    std400:     { label: "400 Superflat",        bots: 400,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 2.181, p99: 10.730, rss: 344.0, joinP50: 4.29, joinP99: 32.90, max: 50.824, throughput: 32.83, cpu: 344.2 } },
    fix400v6:   { label: "400 Fixture · View 6", bots: 400,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 11.859, p99: 33.944, rss: 659.4, joinP50: 5.22, joinP99: 40.79, max: 64.891, throughput: 50.86, cpu: 431.2 } },
    fix800v6:   { label: "800 Fixture · View 6", bots: 800,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 17.060, p99: 39.231, rss: 1249.7, joinP50: 19.28, joinP99: 596.41, max: 76.702, throughput: 76.69, cpu: 672.6 } },
    fix800v10:  { label: "800 Fixture · View 10",bots: 800,  worldMode: "fixture",   serverView: 10, clientView: 10, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 30.250, p99: 54.008, rss: 1326.6, joinP50: 42.24, joinP99: 1054.01, max: 68.465, throughput: 74.79, cpu: 673.3 } },
    fix1000v2:  { label: "1,000 Fixture · View 2",bots: 1000,worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 8.896, p99: 26.728, rss: 1327.8, joinP50: 16.60, joinP99: 951.48, max: 60.616, throughput: 58.55, cpu: 637.3 } },
    storm800:   { label: "800 Join Storm (1ms)", bots: 800,  worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false, ref: null },
    fix200v16:  { label: "200 Fixture · View 16",bots: 200,  worldMode: "fixture",   serverView: 16, clientView: 16, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false, ref: { avg: 17.220, p99: 37.779, rss: 506.7, joinP50: 11.92, joinP99: 94.97, max: 53.731, throughput: 38.86, cpu: 335.1 } },
  };

  // Granular scenarios. Any number can be queued; each runs in its own child
  // process, so the GUI never shares a runtime with the measurement.
  const BENCH_ITEMS = [
    { id: "sf100",    group: "Superflat", label: "100 · view 2",  config: { bots: 100,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false } },
    { id: "sf400",    group: "Superflat", label: "400 · view 2",  config: { bots: 400,  worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix100",   group: "Fixture",   label: "100 · view 2",  config: { bots: 100,  worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix400v2", group: "Fixture",   label: "400 · view 2",  config: { bots: 400,  worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix400v6", group: "Fixture",   label: "400 · view 6",  config: { bots: 400,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix800v6", group: "Fixture",   label: "800 · view 6",  config: { bots: 800,  worldMode: "fixture",   serverView: 6,  clientView: 6,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix400v10",group: "Extreme",   label: "400 · view 10", config: { bots: 400,  worldMode: "fixture",   serverView: 10, clientView: 10, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix800v10",group: "Extreme",   label: "800 · view 10", config: { bots: 800,  worldMode: "fixture",   serverView: 10, clientView: 10, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix200v16",group: "Extreme",   label: "200 · view 16", config: { bots: 200,  worldMode: "fixture",   serverView: 16, clientView: 16, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix1000",  group: "Extreme",   label: "1,000 · view 2",config: { bots: 1000, worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "fix800v2", group: "Extreme",   label: "800 · view 2",  config: { bots: 800,  worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "sf1000",   group: "Superflat", label: "1,000 · view 2",config: { bots: 1000, worldMode: "superflat", serverView: 2,  clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false } },
    { id: "storm800", group: "Pattern",   label: "Join storm · 800",config: { bots: 800, worldMode: "fixture",   serverView: 2,  clientView: 2,  walkSecs: 30, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false } },
    { id: "storm",    group: "Pattern",   label: "Join storm · 1 ms", config: { bots: 400, worldMode: "fixture", serverView: 2, clientView: 2, walkSecs: 30, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false } },
    { id: "still",    group: "Pattern",   label: "Still · 800",   config: { bots: 800, worldMode: "fixture", serverView: 6, clientView: 6, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: true, forceload: false } },
    { id: "forceload",group: "Pattern",   label: "Forceload ×10", config: { bots: 400, worldMode: "fixture", serverView: 6, clientView: 6, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: true } },
  ];

  const BUILTIN_WORLD_PRESETS = [
    { id: "builtin-sf", name: "Superflat · 표준", config: { bots: 100, worldMode: "superflat", serverView: 2, clientView: 10, walkSecs: 30, staggerMs: 2, sendQueueMb: 16, still: false, forceload: false } },
    { id: "builtin-fix", name: "Fixture · 표준", config: { bots: 400, worldMode: "fixture", serverView: 6, clientView: 6, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "builtin-extreme", name: "Fixture · 극한", config: { bots: 800, worldMode: "fixture", serverView: 10, clientView: 10, walkSecs: 30, staggerMs: 5, sendQueueMb: 16, still: false, forceload: false } },
    { id: "builtin-storm", name: "Join Storm", config: { bots: 400, worldMode: "fixture", serverView: 2, clientView: 2, walkSecs: 30, staggerMs: 1, sendQueueMb: 16, still: false, forceload: false } },
  ];

  const I18N = {
    ko: {
      idle: "대기중", running: "실행중", stopping: "중지 중", done: "완료", error: "오류",
      tabBench: "벤치마크", tabConsole: "콘솔", tabHistory: "기록",
      modeBasic: "기본 벤치", modeDetailed: "상세 벤치",
      btnRun: "실행", btnStop: "중지",
      tickBudget: "틱 예산 (50 ms / 20 TPS)",
      kpiAvgMspt: "평균 MSPT", kpiP99Mspt: "p99 MSPT", kpiRss: "피크 메모리 (RSS)", kpiJoin: "접속 지연 (p50 / p99)",
      officialTitle: "공식 기록 대비 성능 비교", cmpAvg: "평균 MSPT", cmpP99: "p99 MSPT", cmpRss: "피크 RSS",
      cmpJoinP50: "접속 p50", cmpJoinP99: "접속 p99", cmpMax: "max MSPT", cmpThroughput: "수신 처리량", cmpCpu: "CPU 사용률",
      presetsTitle: "벤치마크 프리셋", presetsHint: "프리셋 선택 후 상단 실행 버튼을 누르세요",
      worldPresetsTitle: "월드 프리셋", worldPresetsHint: "자주 쓰는 구성을 저장하고 한 번에 적용",
      itemsTitle: "세부 벤치 항목", uploadHistory: "기록 업로드", refreshRanking: "랭킹 새로고침",
      rankingTitle: "글로벌 랭킹", copyJson: "JSON 복사", exportJson: "JSON 저장",
      paramsTitle: "상세 파라미터 설정", profilerTitle: "프로파일러 상세 (상위 틱 구간)",
      historyTitle: "실행 기록",
    },
    en: {
      idle: "Idle", running: "Running", stopping: "Stopping", done: "Done", error: "Error",
      tabBench: "Benchmark", tabConsole: "Console", tabHistory: "History",
      modeBasic: "Basic", modeDetailed: "Detailed",
      btnRun: "Run", btnStop: "Stop",
      tickBudget: "Tick Budget (50 ms / 20 TPS)",
      kpiAvgMspt: "Avg MSPT", kpiP99Mspt: "p99 MSPT", kpiRss: "Peak RSS", kpiJoin: "Join Latency (p50 / p99)",
      officialTitle: "vs Official Ferrite Baseline", cmpAvg: "Avg MSPT", cmpP99: "p99 MSPT", cmpRss: "Peak RSS",
      cmpJoinP50: "Join p50", cmpJoinP99: "Join p99", cmpMax: "Max MSPT", cmpThroughput: "Received Throughput", cmpCpu: "CPU Usage",
      presetsTitle: "Benchmark Presets", presetsHint: "Select a preset and click Run",
      worldPresetsTitle: "World Presets", worldPresetsHint: "Save a configuration and apply it in one click",
      itemsTitle: "Detailed Items", uploadHistory: "Upload Runs", refreshRanking: "Refresh Ranking",
      rankingTitle: "Global Ranking", copyJson: "Copy JSON", exportJson: "Export JSON",
      paramsTitle: "Detailed Parameters", profilerTitle: "Profiler Breakdown (Top Tick Stages)",
      historyTitle: "Run History",
    },
  };

  const STORAGE_THEME = "ferrite-bench-theme";
  const STORAGE_LANG = "ferrite-bench-lang";
  let lang = "ko";
  try { if (localStorage.getItem(STORAGE_LANG) === "en") lang = "en"; } catch (_) {}
  let activePresetKey = "quick100";
  let running = false;
  let startTime = 0;
  let timerId = null;
  let autoScroll = true;
  let logLines = [];
  let currentRun = null;
  let profilerStages = [];
  let benchMeta = { version: "1.1.1", cpus: 0, hasFixtureWorld: true };
  let selectedItems = new Set();
  let queue = [];
  let queueTotal = 0;
  let queueDone = 0;
  let queueActive = false;
  let starting = false;
  let stopping = false;
  let stopTimer = null;
  let startTimer = null;
  let logRenderTimer = null;
  let ranking = { records: [], scenarios: [] };
  let customPresets = [];
  const HISTORY_KEY = "ferrite-bench-history-v1";
  const ITEMS_KEY = "ferrite-bench-items-v1";
  const PRESETS_KEY = "ferrite-bench-world-presets-v1";
  let history = [];
  try {
    history = JSON.parse(localStorage.getItem(HISTORY_KEY) || "[]");
    if (!Array.isArray(history)) history = [];
  } catch (_) {
    history = [];
  }
  try {
    const saved = JSON.parse(localStorage.getItem(ITEMS_KEY) || "[]");
    if (Array.isArray(saved)) selectedItems = new Set(saved);
  } catch (_) {}
  try {
    const saved = JSON.parse(localStorage.getItem(PRESETS_KEY) || "[]");
    if (Array.isArray(saved)) customPresets = saved.filter((p) => p && p.name && p.config);
  } catch (_) {}

  const $ = (id) => document.getElementById(id);
  const finiteNumber = (value) => (value == null || value === "" ? null : Number.isFinite(Number(value)) ? Number(value) : null);
  const escapeHtml = (value) => String(value).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));

  function setPhase(phase) {
    document.body.dataset.phase = phase;
    $("statusLabel").textContent = I18N[lang][phase] || phase;
    $("runButton").disabled = phase === "running" || phase === "stopping";
    // Keep Stop disabled until start_bench has actually stored the child. Otherwise
    // a click can race ahead of the spawn command and be forgotten.
    $("stopButton").disabled = phase !== "running" || starting;
    updateItemButtons();
  }

  const tr = (ko, en) => (lang === "en" ? en : ko);

  function setMode(mode) {
    document.body.dataset.mode = mode;
    document.querySelectorAll(".mode-btn").forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
    if (mode === "basic" && !["quick10", "quick100", "std400", "fix400v6", "fix800v6"].includes(activePresetKey)) {
      applyPreset("quick100");
    }
  }

  function formatElapsed(ms) {
    const s = Math.floor(ms / 1000);
    const m = Math.floor(s / 60);
    return `${String(m).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  }

  function worldName(mode) {
    return { superflat: "Superflat", fixture: "Fixture", both: "Both" }[mode] || mode;
  }

  function resetProgress() {
    const wrap = $("runProgress");
    if (!wrap) return;
    wrap.hidden = false;
    $("progressPhase").textContent = tr("준비 중", "Preparing");
    $("progressPct").textContent = "0%";
    $("progressFill").style.width = "0%";
    $("progressDetail").textContent = tr("워커 프로세스를 시작하는 중…", "Starting worker process…");
    $("progressEta").textContent = "—";
    if (currentRun) currentRun.progressPct = 0;
  }

  function updateProgress(phase, joined, total, elapsed, walkElapsed) {
    const wrap = $("runProgress");
    if (!wrap) return;
    wrap.hidden = false;
    const walkSecs = Math.max(1, Number(currentRun?.walkSecs) || 30);
    const pct = phase === "walk"
      ? 44 + Math.min(1, walkElapsed / walkSecs) * 56
      : Math.min(44, total ? (joined / total) * 44 : 0);
    if (phase === "prepare") {
      $("progressPhase").textContent = tr("데이터 준비 중", "Preparing data");
      $("progressDetail").textContent = tr(`바닐라 데이터 준비 중 (최초 1회, 수 분 소요) · 경과 ${elapsed.toFixed(0)}s`, `preparing vanilla data (first run, can take minutes) · ${elapsed.toFixed(0)}s`);
      $("progressEta").textContent = tr(`경과 ${elapsed.toFixed(0)}s`, `${elapsed.toFixed(0)}s elapsed`);
      return;
    }
    if (currentRun) currentRun.progressPct = pct;
    $("progressPhase").textContent = phase === "walk"
      ? tr("주행 측정", "Measured walk")
      : tr("봇 접속 중", "Joining bots");
    $("progressPct").textContent = `${pct.toFixed(0)}%`;
    $("progressFill").style.width = `${pct.toFixed(1)}%`;
    $("progressDetail").textContent = phase === "walk"
      ? tr(`주행 ${walkElapsed.toFixed(1)} / ${walkSecs}s · 접속 ${joined}/${total}`, `walking ${walkElapsed.toFixed(1)} / ${walkSecs}s · joined ${joined}/${total}`)
      : tr(`접속 ${joined} / ${total} · 경과 ${elapsed.toFixed(1)}s`, `joined ${joined} / ${total} · ${elapsed.toFixed(1)}s elapsed`);
    $("progressEta").textContent = phase === "walk"
      ? tr(`남은 주행 ~${Math.max(0, Math.ceil(walkSecs - walkElapsed))}s`, `~${Math.max(0, Math.ceil(walkSecs - walkElapsed))}s walk left`)
      : tr(`경과 ${elapsed.toFixed(1)}s`, `${elapsed.toFixed(1)}s elapsed`);
  }

  function finishProgress(stopped, ok) {
    const wrap = $("runProgress");
    if (!wrap) return;
    wrap.hidden = false;
    const pct = stopped ? Number(currentRun?.progressPct || 0) : ok ? 100 : Number(currentRun?.progressPct || 0);
    $("progressPhase").textContent = stopped ? tr("중지됨", "Stopped") : ok ? tr("측정 완료", "Run complete") : tr("오류", "Error");
    $("progressPct").textContent = `${pct.toFixed(0)}%`;
    $("progressFill").style.width = `${pct.toFixed(1)}%`;
    $("progressDetail").textContent = stopped
      ? tr("중지 요청으로 실행을 종료했습니다", "Run terminated by stop request")
      : ok ? tr("모든 측정이 끝났습니다", "All measurements finished") : tr("벤치마크가 비정상 종료되었습니다", "Benchmark exited unexpectedly");
    $("progressEta").textContent = "—";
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
    if (view === "history") refreshRanking(true);
  }

  function setCompareMetric(barMineId, barRefId, valMineId, valRefId, deltaId, mine, ref, unit, higherIsBetter = false) {
    mine = finiteNumber(mine);
    ref = finiteNumber(ref);
    const digits = unit === "MiB" ? 0 : unit === "%" ? 1 : 2;
    const refText = ref != null ? `${ref.toFixed(digits)} ${unit}` : "—";
    $(valRefId).textContent = refText;
    if (mine == null || ref == null) {
      $(valMineId).textContent = mine != null ? `${mine.toFixed(digits)} ${unit}` : "—";
      $(barMineId).style.width = "0%";
      $(barRefId).style.width = ref != null ? "60%" : "0%";
      $(deltaId).textContent = "—";
      $(deltaId).className = "compare-delta";
      return null;
    }
    const maxV = Math.max(mine, ref, 0.01);
    $(barMineId).style.width = `${Math.max(4, (mine / maxV) * 100).toFixed(1)}%`;
    $(barRefId).style.width = `${Math.max(4, (ref / maxV) * 100).toFixed(1)}%`;
    $(valMineId).textContent = `${mine.toFixed(digits)} ${unit}`;
    const pct = ((mine - ref) / ref) * 100;
    const better = higherIsBetter ? mine >= ref : mine <= ref;
    const ratio = higherIsBetter ? mine / Math.max(ref, 0.001) : ref / Math.max(mine, 0.001);
    $(deltaId).textContent = `${pct >= 0 ? "+" : ""}${pct.toFixed(1)}% (${ratio.toFixed(2)}×)`;
    $(deltaId).className = `compare-delta ${better ? "faster" : "slower"}`;
    return { pct, ratio, faster: better };
  }

  function renderWalkedChip() {
    const walked = currentRun?.walked || "—";
    const rate = currentRun?.joinsPerSecond;
    $("kpiWalked").textContent = rate != null
      ? `완주 ${walked} · ${rate.toFixed(1)} joins/s`
      : `완주 ${walked}`;
  }

  function refreshComparison(run) {
    const preset = PRESETS[activePresetKey];
    const ref = run?.ref || preset?.ref || null;
    const label = run?.presetLabel || preset?.label || "Custom";
    $("officialRefLabel").textContent = `기준: ${label} · Ferrite 공식 (Xeon 8358 12vCPU)`;
    const avgCmp = setCompareMetric("barMineAvg", "barRefAvg", "valMineAvg", "valRefAvg", "cmpAvgDelta", run?.avgMspt, ref?.avg, "ms");
    setCompareMetric("barMineP99", "barRefP99", "valMineP99", "valRefP99", "cmpP99Delta", run?.p99Mspt, ref?.p99, "ms");
    setCompareMetric("barMineRss", "barRefRss", "valMineRss", "valRefRss", "cmpRssDelta", run?.rssMb, ref?.rss, "MiB");
    setCompareMetric("barMineJoinP50", "barRefJoinP50", "valMineJoinP50", "valRefJoinP50", "cmpJoinP50Delta", run?.joinP50, ref?.joinP50, "ms");
    setCompareMetric("barMineJoinP99", "barRefJoinP99", "valMineJoinP99", "valRefJoinP99", "cmpJoinP99Delta", run?.joinP99, ref?.joinP99, "ms");
    setCompareMetric("barMineMax", "barRefMax", "valMineMax", "valRefMax", "cmpMaxDelta", run?.maxMspt, ref?.max, "ms");
    setCompareMetric("barMineThroughput", "barRefThroughput", "valMineThroughput", "valRefThroughput", "cmpThroughputDelta", run?.throughput, ref?.throughput, "MiB/s", true);
    setCompareMetric("barMineCpu", "barRefCpu", "valMineCpu", "valRefCpu", "cmpCpuDelta", run?.cpuPct, ref?.cpu, "%");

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

  function configFromForm() {
    return {
      bots: Number($("inpBots").value) || 100,
      worldMode: $("inpWorld").value,
      serverView: Number($("inpServerView").value) || 2,
      clientView: Number($("inpClientView").value) || 10,
      walkSecs: Number($("inpWalkSecs").value) || 30,
      staggerMs: Number($("inpStagger").value) || 2,
      sendQueueMb: Number($("inpQueueMb").value) || 16,
      still: $("inpStill").checked,
      forceload: $("inpForceload").checked,
    };
  }

  function applyConfigToForm(p) {
    $("inpBots").value = p.bots;
    $("inpWorld").value = p.worldMode;
    $("inpServerView").value = p.serverView;
    $("inpClientView").value = p.clientView;
    $("inpWalkSecs").value = p.walkSecs;
    $("inpStagger").value = p.staggerMs;
    $("inpQueueMb").value = p.sendQueueMb;
    $("inpStill").checked = Boolean(p.still);
    $("inpForceload").checked = Boolean(p.forceload);
    updateEta();
  }

  function applyPreset(key) {
    const p = PRESETS[key];
    if (!p) return;
    activePresetKey = key;
    applyConfigToForm(p);
    document.querySelectorAll(".preset-card").forEach((c) => c.classList.toggle("active", c.dataset.preset === key));
    refreshComparison(null);
  }

  function presetConfig(p) {
    return {
      bots: p.bots, worldMode: p.worldMode, serverView: p.serverView, clientView: p.clientView,
      walkSecs: p.walkSecs, staggerMs: p.staggerMs, sendQueueMb: p.sendQueueMb,
      still: Boolean(p.still), forceload: Boolean(p.forceload),
    };
  }

  function renderWorldPresets() {
    const strip = $("worldPresetStrip");
    strip.textContent = "";
    const all = [
      ...BUILTIN_WORLD_PRESETS.map((p) => ({ ...p, builtin: true })),
      ...customPresets.map((p) => ({ ...p, builtin: false })),
    ];
    for (const preset of all) {
      const chip = document.createElement("span");
      chip.className = "world-chip";
      const apply = document.createElement("button");
      apply.type = "button";
      apply.className = "world-chip-apply";
      apply.dataset.worldPreset = preset.id;
      apply.textContent = preset.name;
      chip.appendChild(apply);
      if (!preset.builtin) {
        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "world-chip-remove";
        remove.dataset.deletePreset = preset.id;
        remove.setAttribute("aria-label", `${preset.name} 삭제`);
        remove.textContent = "×";
        chip.appendChild(remove);
      }
      strip.appendChild(chip);
    }
  }

  function saveWorldPreset() {
    const name = ($("worldPresetName").value.trim() || `내 프리셋 ${customPresets.length + 1}`).slice(0, 40);
    const config = configFromForm();
    customPresets = customPresets.filter((p) => p.name !== name);
    customPresets.unshift({ id: `custom-${Date.now()}`, name, config });
    customPresets = customPresets.slice(0, 12);
    try {
      localStorage.setItem(PRESETS_KEY, JSON.stringify(customPresets));
    } catch (_) {}
    $("worldPresetName").value = "";
    $("worldPresetStatus").textContent = `저장됨 · ${name}`;
    renderWorldPresets();
  }

  function applyWorldPreset(preset) {
    activePresetKey = null;
    applyConfigToForm(preset.config);
    document.querySelectorAll(".preset-card").forEach((c) => c.classList.remove("active"));
    refreshComparison(null);
  }

  function renderItems() {
    const grid = $("itemsGrid");
    grid.textContent = "";
    for (const item of BENCH_ITEMS) {
      const label = document.createElement("label");
      label.className = `item-card${selectedItems.has(item.id) ? " active" : ""}`;
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.checked = selectedItems.has(item.id);
      checkbox.dataset.item = item.id;
      const text = document.createElement("span");
      text.className = "item-text";
      const group = document.createElement("em");
      group.textContent = item.group;
      const strong = document.createElement("strong");
      strong.textContent = item.label;
      const meta = document.createElement("span");
      meta.textContent = `${item.config.bots} bots · ${item.config.serverView}v · ${item.config.walkSecs + 8}s`;
      text.append(group, strong, meta);
      label.append(checkbox, text);
      grid.appendChild(label);
    }
    updateItemButtons();
  }

  function itemSeconds() {
    return BENCH_ITEMS
      .filter((item) => selectedItems.has(item.id))
      .reduce((total, item) => total + item.config.walkSecs + 12, 0);
  }

  function updateItemButtons() {
    const count = selectedItems.size;
    const button = $("runSelectedItems");
    if (!button) return;
    button.disabled = running || count === 0;
    button.textContent = count ? `선택 항목 실행 (${count})` : "선택 항목 실행";
    $("itemsSelected").textContent = `${count}개 선택 · 예상 ${Math.floor(itemSeconds() / 60)}분 ${itemSeconds() % 60}초`;
  }

  function persistItems() {
    try {
      localStorage.setItem(ITEMS_KEY, JSON.stringify([...selectedItems]));
    } catch (_) {}
  }

  function scheduleRenderLogs() {
    if (logRenderTimer) return;
    logRenderTimer = setTimeout(() => {
      logRenderTimer = null;
      renderLogs();
    }, 90);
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
        <span class="prof-name" title="${escapeHtml(s.name)}">${escapeHtml(s.name)}</span>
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

  function worldMetrics(world) {
    if (!currentRun) return null;
    currentRun.worlds ||= {};
    currentRun.worlds[world] ||= {};
    return currentRun.worlds[world];
  }

  function parseMetrics(line) {
    if (!currentRun) return;
    let m;
    if ((m = line.match(/^PROGRESS phase=(prepare|join|walk) joined=(\d+)\/(\d+) elapsed_s=([\d.]+) walk_elapsed_s=([\d.]+)/))) {
      updateProgress(m[1], Number(m[2]), Number(m[3]), Number(m[4]), Number(m[5]));
      return;
    }
    if ((m = line.match(/^(superflat|fixture) workload:\s*bots=(\d+),\s*joined=(\d+)\/(\d+),\s*walked_to_deadline=(\d+)\/(\d+)/))) {
      const metrics = worldMetrics(m[1]);
      metrics.walked = `${m[5]}/${m[6]}`;
      currentRun.walked = metrics.walked;
      renderWalkedChip();
    }
    if ((m = line.match(/^(superflat|fixture) bot join time:.*p50=([\d.]+)\s*ms.*p99=([\d.]+)\s*ms/))) {
      const metrics = worldMetrics(m[1]);
      metrics.joinP50 = Number(m[2]);
      metrics.joinP99 = Number(m[3]);
      currentRun.joinP50 = metrics.joinP50;
      currentRun.joinP99 = metrics.joinP99;
      $("kpiJoin").textContent = `${metrics.joinP50.toFixed(1)} / ${metrics.joinP99.toFixed(1)} ms`;
    }
    if ((m = line.match(/^(superflat|fixture) mspt distribution:.*p50=([\d.]+),\s*p90=([\d.]+),\s*p99=([\d.]+),\s*p99_9=([\d.]+),\s*max=([\d.]+)/))) {
      const metrics = worldMetrics(m[1]);
      Object.assign(metrics, {
        p50Mspt: Number(m[2]), p90Mspt: Number(m[3]), p99Mspt: Number(m[4]),
        p999Mspt: Number(m[5]), maxMspt: Number(m[6]),
      });
      currentRun.p50Mspt = metrics.p50Mspt;
      currentRun.p90Mspt = metrics.p90Mspt;
      currentRun.p999Mspt = metrics.p999Mspt;
      currentRun.maxMspt = metrics.maxMspt;
      $("kpiMaxMspt").textContent = `p50 ${metrics.p50Mspt.toFixed(2)} · p90 ${metrics.p90Mspt.toFixed(2)} · max ${metrics.maxMspt.toFixed(2)} ms`;
    }
    if ((m = line.match(/^(superflat|fixture) throughput:.*=\s*([\d.]+)\s*MiB\/s total/))) {
      worldMetrics(m[1]).throughput = Number(m[2]);
      currentRun.throughput = Number(m[2]);
      $("throughputChip").textContent = `처리량: ${Number(m[2]).toFixed(2)} MiB/s`;
    }
    if ((m = line.match(/join phase duration: ([\d.]+) s, ([\d.]+) joins\/s/))) {
      currentRun.joinSeconds = Number(m[1]);
      currentRun.joinsPerSecond = Number(m[2]);
      renderWalkedChip();
    }
    if ((m = line.match(/^(superflat|fixture): bots=(\d+),\s*avg_mspt=([\d.]+),\s*p50_mspt=([\d.]+),\s*p90_mspt=([\d.]+),\s*p99_mspt=([\d.]+),\s*p99_9_mspt=([\d.]+),\s*rss_mb=([\d.]+),.*?\bcpu_percent=([\d.]+)/))) {
      const metrics = worldMetrics(m[1]);
      Object.assign(metrics, {
        bots: Number(m[2]),
        avgMspt: Number(m[3]),
        p50Mspt: Number(m[4]),
        p90Mspt: Number(m[5]),
        p99Mspt: Number(m[6]),
        p999Mspt: Number(m[7]),
        rssMb: Number(m[8]),
        cpuPct: Number(m[9]),
      });
      currentRun.avgMspt = metrics.avgMspt;
      currentRun.p50Mspt = metrics.p50Mspt;
      currentRun.p90Mspt = metrics.p90Mspt;
      currentRun.p99Mspt = metrics.p99Mspt;
      currentRun.p999Mspt = metrics.p999Mspt;
      currentRun.rssMb = metrics.rssMb;
      currentRun.cpuPct = metrics.cpuPct;
      const received = line.match(/received_mb=([\d.]+),\s*received_kib_per_bot=([\d.]+)/);
      if (received) {
        currentRun.receivedMb = Number(received[1]);
        currentRun.receivedKibPerBot = Number(received[2]);
      }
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

  function uploadCell(entry, index) {
    const uploaded = Array.isArray(entry.uploaded) ? entry.uploaded.filter((r) => r && r.rank != null) : [];
    if (!uploaded.length) {
      return `<button class="mini-upload" type="button" data-upload="${index}">업로드</button>`;
    }
    return uploaded.map((r) =>
      `<span class="rank-chip" title="${r.integrity === "sha256" ? "SHA-256 receipt verified" : "unverified"}">${r.integrity === "sha256" ? "✓ " : ""}#${escapeHtml(r.rank)}</span>`
    ).join(" ");
  }

  function renderHistory() {
    const body = $("historyBody");
    history = history.filter((entry) => entry && typeof entry === "object");
    if (!history.length) {
      body.innerHTML = `<tr class="empty-row"><td colspan="8">${lang === "en" ? "No completed benchmark runs yet." : "아직 완료된 벤치마크 기록이 없습니다."}</td></tr>`;
      return;
    }
    body.innerHTML = history.map((h, index) => {
      const avg = finiteNumber(h.avgMspt);
      const p99 = finiteNumber(h.p99Mspt);
      const rss = finiteNumber(h.rssMb);
      return `
      <tr>
        <td>${escapeHtml(h.time || "—")}</td>
        <td>${escapeHtml(h.label || "—")}</td>
        <td>${avg != null ? avg.toFixed(2) + " ms" : "—"}</td>
        <td>${p99 != null ? p99.toFixed(2) + " ms" : "—"}</td>
        <td>${escapeHtml(h.officialDelta || "—")}</td>
        <td>${rss != null ? rss.toFixed(1) + " MiB" : "—"}</td>
        <td>${escapeHtml(h.walked || "—")}</td>
        <td>${uploadCell(h, index)}</td>
      </tr>`;
    }).join("");
  }

  function historyWorlds(entry) {
    if (entry.worlds && Object.keys(entry.worlds).length) {
      return Object.fromEntries(
        Object.entries(entry.worlds).filter(([, metrics]) => metrics && finiteNumber(metrics.avgMspt) != null)
      );
    }
    if (entry.worldMode === "both") return {};
    if (finiteNumber(entry.avgMspt) == null) return {};
    return {
      [entry.worldMode || "superflat"]: {
        avgMspt: entry.avgMspt,
        p99Mspt: entry.p99Mspt ?? entry.avgMspt,
        rssMb: entry.rssMb ?? 0,
        cpuPct: entry.cpuPct ?? 0,
        joinP50: entry.joinP50 ?? 0,
        joinP99: entry.joinP99 ?? 0,
        throughput: entry.throughput ?? 0,
      },
    };
  }

  function makeRunId() {
    try { return crypto.randomUUID(); } catch (_) { return `${Date.now()}-${Math.random().toString(16).slice(2)}`; }
  }

  async function proofFor(payload) {
    if (!globalThis.crypto?.subtle) return "";
    const values = [payload.avgMspt, payload.p99Mspt, payload.rssMb, payload.cpuPct, payload.joinP50, payload.joinP99, payload.throughput];
    if (values.some((value) => !Number.isFinite(Number(value)))) return "";
    const canonical = [
      payload.version,
      payload.runId,
      payload.bots,
      payload.world,
      payload.serverView,
      payload.clientView,
      Number(payload.avgMspt).toFixed(3),
      Number(payload.p99Mspt).toFixed(3),
      Number(payload.rssMb).toFixed(1),
      Number(payload.cpuPct).toFixed(1),
      Number(payload.joinP50).toFixed(3),
      Number(payload.joinP99).toFixed(3),
      Number(payload.throughput).toFixed(2),
    ].join("|");
    const digest = await globalThis.crypto.subtle.digest("SHA-256", new TextEncoder().encode(canonical));
    return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
  }

  async function uploadEntry(entry) {
    const worlds = historyWorlds(entry);
    const names = Object.keys(worlds);
    if (!names.length) throw new Error("업로드할 월드 지표가 없습니다 (Both 실행은 각 월드 완료 후 다시 시도).");
    const results = Array.isArray(entry.uploaded) ? entry.uploaded.slice() : [];
    const alreadyUploaded = new Set(results.map((result) => result?.world));
    const baseRunId = entry.runId || makeRunId();
    try {
      for (const world of names.filter((name) => !alreadyUploaded.has(name))) {
        const metrics = worlds[world];
        const labelBots = Number((entry.label || "").match(/^(\d+)b/)?.[1]);
        const payload = {
          version: benchMeta.version || "1.1.1",
          runId: `${baseRunId}-${world}`.slice(0, 64),
          bots: finiteNumber(entry.bots) || finiteNumber(labelBots) || 100,
          world,
          serverView: finiteNumber(entry.serverView) || 2,
          clientView: finiteNumber(entry.clientView) || 10,
          avgMspt: finiteNumber(metrics.avgMspt),
          p99Mspt: finiteNumber(metrics.p99Mspt) ?? finiteNumber(metrics.avgMspt),
          rssMb: finiteNumber(metrics.rssMb) ?? 0,
          cpuPct: finiteNumber(metrics.cpuPct) ?? 0,
          joinP50: finiteNumber(metrics.joinP50) ?? 0,
          joinP99: finiteNumber(metrics.joinP99) ?? 0,
          throughput: finiteNumber(metrics.throughput) ?? 0,
          label: entry.label,
          machine: `${navigator.platform || "PC"} · ${benchMeta.cpus || "?"}T`,
          note: `${entry.presetLabel || "Custom"} · ${entry.time}`,
        };
        payload.proof = await proofFor(payload);
        const response = await fetch(`${HUB_URL}/api/benchmarks`, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify(payload),
        });
        const body = await response.json().catch(() => ({}));
        if (!response.ok) throw new Error(body.error || `HTTP ${response.status}`);
        results.push({ world, rank: body.rank, total: body.scenarioCount, integrity: body.integrity || "unverified" });
        // Keep successful world uploads even if a later world fails: the hub already
        // accepted them and a retry must not create a second entry for the same run.
        entry.uploaded = results.slice();
        persistHistory();
      }
    } catch (error) {
      entry.uploaded = results.slice();
      persistHistory();
      throw error;
    }
    return results;
  }

  async function uploadOne(index) {
    const entry = history[index];
    if (!entry) return;
    $("uploadStatus").textContent = "업로드 중…";
    try {
      const results = await uploadEntry(entry);
      $("uploadStatus").textContent = results
        .map((r) => `${worldName(r.world)} #${r.rank}/${r.total}`)
        .join(" · ");
      renderHistory();
      refreshRanking(true);
    } catch (error) {
      $("uploadStatus").textContent = `업로드 실패: ${error.message}`;
      persistHistory();
      renderHistory();
    }
  }

  async function uploadAll() {
    const pending = history.filter((entry) => {
      const uploaded = new Set((Array.isArray(entry.uploaded) ? entry.uploaded : []).map((result) => result?.world));
      return Object.keys(historyWorlds(entry)).some((world) => !uploaded.has(world));
    });
    if (!pending.length) {
      $("uploadStatus").textContent = "업로드할 새 기록이 없습니다.";
      return;
    }
    let done = 0;
    for (const entry of pending) {
      $("uploadStatus").textContent = `업로드 중 ${done + 1}/${pending.length}…`;
      try {
        await uploadEntry(entry);
      } catch (error) {
        $("uploadStatus").textContent = `업로드 실패 (${done}/${pending.length}): ${error.message}`;
        persistHistory();
        renderHistory();
        refreshRanking(true);
        return;
      }
      done += 1;
    }
    persistHistory();
    renderHistory();
    $("uploadStatus").textContent = `${done}개 기록 업로드 완료`;
    refreshRanking(true);
  }

  function fillRankingScenarios() {
    const select = $("rankingScenario");
    const current = select.value;
    select.innerHTML = `<option value="">전체 시나리오</option>${ranking.scenarios.map((s) =>
      `<option value="${escapeHtml(s.key)}">${escapeHtml(s.label)} · ${s.count}개</option>`
    ).join("")}`;
    if (ranking.scenarios.some((s) => s.key === current)) select.value = current;
  }

  function renderRanking() {
    const body = $("rankingBody");
    if (!ranking.records.length) {
      body.innerHTML = `<tr class="empty-row"><td colspan="6">아직 기록이 없습니다. 첫 기록을 업로드해보세요.</td></tr>`;
      return;
    }
    const scenario = $("rankingScenario").value;
    const rows = (scenario ? ranking.records.filter((r) => r.scenario === scenario) : ranking.records).slice(0, 40);
    body.innerHTML = rows.map((r) => `
      <tr>
        <td>#${r.rank}</td>
        <td>${escapeHtml(r.scenarioLabel)}</td>
        <td>${Number(r.avgMspt).toFixed(2)} ms</td>
        <td>${Number(r.p99Mspt).toFixed(2)} ms</td>
        <td>${escapeHtml(r.machine || "—")}</td>
        <td>v${escapeHtml(r.version || "—")}</td>
      </tr>
    `).join("");
  }

  async function refreshRanking(quiet) {
    if (!quiet) $("uploadStatus").textContent = "랭킹 불러오는 중…";
    try {
      const response = await fetch(`${HUB_URL}/api/benchmarks?limit=500`, { cache: "no-store" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      ranking = await response.json();
      fillRankingScenarios();
      renderRanking();
      const official = ranking.records.filter((r) => r.official).length;
      $("rankingMeta").textContent = `${ranking.records.length}개 기록 · 공식 ${official}`;
      if (!quiet) $("uploadStatus").textContent = "랭킹 갱신 완료";
    } catch (error) {
      if (!quiet) $("uploadStatus").textContent = `랭킹 연결 실패: ${error.message}`;
    }
  }

  async function startRun(configOverride, queueLabel) {
    if (running || !invoke) return;
    const config = configOverride || configFromForm();
    const preset = PRESETS[activePresetKey];
    const matchesPreset = !configOverride && preset
      && preset.bots === config.bots
      && preset.worldMode === config.worldMode
      && preset.serverView === config.serverView;
    currentRun = {
      time: new Date().toLocaleTimeString(),
      runId: (() => {
        try { return crypto.randomUUID(); } catch (_) { return `${Date.now()}-${Math.random().toString(16).slice(2)}`; }
      })(),
      label: `${config.bots}b · ${worldName(config.worldMode)} · v${config.serverView}${queueLabel ? ` · ${queueLabel}` : ""}`,
      presetLabel: matchesPreset ? preset.label : "Custom",
      ref: matchesPreset ? preset.ref : null,
      bots: config.bots,
      worldMode: config.worldMode,
      serverView: config.serverView,
      clientView: config.clientView,
      walkSecs: config.walkSecs,
      staggerMs: config.staggerMs,
      sendQueueMb: config.sendQueueMb,
      still: config.still,
      forceload: config.forceload,
      avgMspt: null, p50Mspt: null, p90Mspt: null, p99Mspt: null, p999Mspt: null,
      maxMspt: null, rssMb: null, cpuPct: null, throughput: null, receivedMb: null,
      receivedKibPerBot: null, joinSeconds: null, joinsPerSecond: null, walked: null, officialDelta: null,
      worlds: {},
    };
    profilerStages = [];
    stopping = false;
    clearTimeout(stopTimer);
    resetProgress();
    logLines = [`[Ferrite Bench] Starting: ${currentRun.label} (walk=${config.walkSecs}s, stagger=${config.staggerMs}ms, queue=${config.sendQueueMb}MiB)${queueLabel ? ` [${queueLabel}]` : ""}`];
    renderLogs();
    refreshComparison(currentRun);
    running = true;
    starting = true;
    clearTimeout(startTimer);
    startTimer = setTimeout(() => {
      if (!starting) return;
      starting = false;
      logLines.push("[ERROR] worker start timed out after 12 s — the GUI never received bench-started. Forcing the run back to idle.");
      renderLogs();
      if (running) {
        running = false;
        stopping = false;
        clearInterval(timerId);
        setPhase("error");
        finishProgress(false, false);
        invoke("stop_bench").catch(() => {});
      }
    }, 12000);
    startTime = Date.now();
    setPhase("running");
    clearInterval(timerId);
    timerId = setInterval(() => {
      $("elapsedTime").textContent = formatElapsed(Date.now() - startTime);
    }, 250);
    try {
      await invoke("start_bench", {
        config: {
          ...config,
          forceloadCycles: config.forceload ? 10 : null,
          externalAddr: $("inpExternal").value.trim() || null,
        },
      });
      starting = false;
      clearTimeout(startTimer);
      if (running) setPhase("running");
    } catch (err) {
      running = false;
      starting = false;
      stopping = false;
      queue = [];
      queueActive = false;
      queueTotal = 0;
      queueDone = 0;
      clearTimeout(startTimer);
      clearInterval(timerId);
      setPhase("error");
      finishProgress(false, false);
      logLines.push(`[ERROR] ${err}`);
      renderLogs();
    }
  }

  function startNextQueued() {
    if (!queue.length) {
      queueActive = false;
      return;
    }
    const config = queue.shift();
    queueDone += 1;
    startRun(config, `${queueDone}/${queueTotal}`);
  }

  function startQueue(configs) {
    if (running || !configs.length) return;
    queue = configs.slice();
    queueTotal = queue.length;
    queueDone = 0;
    queueActive = true;
    startNextQueued();
  }

  function runSelected() {
    const configs = BENCH_ITEMS.filter((item) => selectedItems.has(item.id)).map((item) => item.config);
    startQueue(configs);
  }

  async function stopRun() {
    if (!invoke || !running || stopping || starting) return;
    stopping = true;
    clearTimeout(startTimer);
    queue = [];
    queueActive = false;
    setPhase("stopping");
    logLines.push("[Ferrite Bench] Stop requested — terminating the benchmark process tree…");
    renderLogs();
    // The Rust side kills the whole tree (taskkill /T on Windows). Do not leave the
    // UI stuck on "stopping" if the event loop is wedged.
    clearTimeout(stopTimer);
    stopTimer = setTimeout(() => {
      if (!running) return;
      running = false;
      stopping = false;
      setPhase("idle");
      finishProgress(true, false);
    }, 6000);
    try {
      await invoke("stop_bench");
    } catch (err) {
      logLines.push(`[ERROR] stop_bench: ${err}`);
      renderLogs();
    }
    if (running) {
      running = false;
      stopping = false;
      clearTimeout(stopTimer);
      setPhase("idle");
      finishProgress(true, false);
    }
  }

  function applyLang(next) {
    lang = next === "en" ? "en" : "ko";
    try { localStorage.setItem(STORAGE_LANG, lang); } catch (_) {}
    document.querySelectorAll("[data-i18n]").forEach((el) => {
      const k = el.dataset.i18n;
      if (I18N[lang][k]) el.textContent = I18N[lang][k];
    });
    $("langSelect").value = lang;
    document.documentElement.lang = lang;
    setPhase(document.body.dataset.phase || "idle");
    refreshComparison(currentRun);
    renderItems();
    renderHistory();
    renderWorldPresets();
    if (ranking.records.length) renderRanking();
    updateNavIndicator();
  }

  function applyTheme(next) {
    const theme = next === "light" ? "light" : "dark";
    document.body.dataset.theme = theme;
    try { localStorage.setItem(STORAGE_THEME, theme); } catch (_) {}
  }

  document.querySelectorAll(".dock-tab").forEach((b) => b.addEventListener("click", () => switchView(b.dataset.view)));
  document.querySelectorAll(".mode-btn").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode)));
  document.querySelectorAll(".preset-card").forEach((c) => c.addEventListener("click", () => applyPreset(c.dataset.preset)));
  $("runButton").addEventListener("click", () => startRun());
  $("stopButton").addEventListener("click", stopRun);
  $("langSelect").addEventListener("change", (e) => applyLang(e.target.value));
  $("themeButton").addEventListener("click", () => {
    applyTheme(document.body.dataset.theme === "dark" ? "light" : "dark");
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
  $("itemsGrid").addEventListener("change", (event) => {
    const id = event.target.dataset.item;
    if (!id) return;
    if (event.target.checked) selectedItems.add(id);
    else selectedItems.delete(id);
    persistItems();
    renderItems();
  });
  $("selectAllItems").addEventListener("click", () => {
    if (selectedItems.size === BENCH_ITEMS.length) selectedItems.clear();
    else selectedItems = new Set(BENCH_ITEMS.map((item) => item.id));
    persistItems();
    renderItems();
  });
  $("runSelectedItems").addEventListener("click", runSelected);
  $("saveWorldPreset").addEventListener("click", saveWorldPreset);
  $("worldPresetStrip").addEventListener("click", (event) => {
    const applyId = event.target.dataset.worldPreset;
    if (applyId) {
      const preset = [...BUILTIN_WORLD_PRESETS, ...customPresets].find((p) => p.id === applyId);
      if (preset) applyWorldPreset(preset);
      return;
    }
    const deleteId = event.target.dataset.deletePreset;
    if (deleteId) {
      customPresets = customPresets.filter((p) => p.id !== deleteId);
      try { localStorage.setItem(PRESETS_KEY, JSON.stringify(customPresets)); } catch (_) {}
      $("worldPresetStatus").textContent = "프리셋 삭제됨";
      renderWorldPresets();
    }
  });
  $("historyBody").addEventListener("click", (event) => {
    const index = event.target.dataset.upload;
    if (index != null) uploadOne(Number(index));
  });
  $("uploadHistoryButton").addEventListener("click", uploadAll);
  $("refreshRankingButton").addEventListener("click", () => refreshRanking(false));
  $("rankingScenario").addEventListener("change", renderRanking);
  ["inpWalkSecs", "inpWorld"].forEach((id) => $(id).addEventListener("input", updateEta));
  document.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      startRun();
    }
    if (event.key === "Escape" && running) stopRun();
  });

  window.addEventListener("resize", updateNavIndicator);
  try {
    const savedTheme = localStorage.getItem(STORAGE_THEME);
    applyTheme(savedTheme === "light" ? "light" : "dark");
  } catch (_) { applyTheme("dark"); }
  applyLang(lang);
  applyPreset("quick100");
  updateNavIndicator();
  refreshRanking(true);

  if (invoke) {
    invoke("bench_info").then((info) => {
      benchMeta = info;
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

  // A denied core:event permission used to fail silently: the run started, but the window
  // never received bench-log/progress/done and sat on "워커 프로세스를 시작하는 중" forever.
  const listenSafe = (name, handler) => {
    const pending = listen(name, handler);
    if (pending && typeof pending.catch === "function") {
      pending.catch((err) => {
        logLines.push(`[ERROR] cannot listen for "${name}" (core:event permission): ${err}`);
        renderLogs();
      });
    }
  };

  if (listen) {
    listenSafe("bench-log", (ev) => {
      const line = String(ev.payload ?? "");
      logLines.push(line);
      if (logLines.length > 5000) logLines.shift();
      parseMetrics(line);
      // The old path rewrote the entire 5,000-line viewport for every line. At
      // 1,000-bot log rates that made the GUI itself look like the bottleneck.
      scheduleRenderLogs();
    });
    listenSafe("bench-started", (ev) => {
      if (!running) return;
      clearTimeout(startTimer);
      starting = false;
      // Leave the initial text as soon as the child exists; its first PROGRESS line follows.
      $("progressDetail").textContent = tr("워커 프로세스 시작됨 · 데이터 준비 중…", "Worker started · preparing data…");
      if (ev.payload != null) logLines.push(`[Ferrite Bench] Worker process started (pid ${ev.payload}).`);
      renderLogs();
      if (running && !stopping) setPhase("running");
    });
    listenSafe("bench-stopping", () => setPhase("stopping"));
    listenSafe("bench-done", (ev) => {
      running = false;
      starting = false;
      stopping = false;
      clearTimeout(startTimer);
      clearTimeout(stopTimer);
      clearInterval(timerId);
      const { ok, stopped } = ev.payload || {};
      const wasStopped = Boolean(stopped);
      setPhase(wasStopped ? "idle" : ok ? "done" : "error");
      finishProgress(wasStopped, Boolean(ok));
      if (!wasStopped && currentRun && currentRun.avgMspt != null) {
        history.unshift(currentRun);
        history = history.slice(0, 50);
        persistHistory();
        renderHistory();
      }
      logLines.push(`[Ferrite Bench] Finished (ok=${ok}, stopped=${wasStopped})`);
      renderLogs();
      if (queueActive && ok && !wasStopped && queue.length) {
        setTimeout(startNextQueued, 700);
      } else {
        queue = [];
        queueActive = false;
      }
    });
  }
})();
