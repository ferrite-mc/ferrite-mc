// Ferrite v2 Liquid Glass Command-Center Shell. Rust owns the server; JS renders & dispatches.
(() => {
  const $ = (s) => document.querySelector(s);
  const $$ = (s) => Array.from(document.querySelectorAll(s));
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke ?? (async () => null);
  const listen = tauri?.event?.listen ?? (async () => () => {});
  const appWindow = tauri?.window?.getCurrentWindow?.();

  const STORAGE_THEME = 'ferrite.ui.theme';
  const STORAGE_HISTORY = 'ferrite.ui.history';

  const el = {
    start: $('#startButton'),
    stop: $('#stopButton'),
    navTabs: $$('#navDock .dock-tab'),
    navIndicator: $('#navIndicator'),
    viewConsole: $('#viewConsole'),
    viewSettings: $('#viewSettings'),
    commandForm: $('#commandForm'),
    command: $('#commandInput'),
    send: $('#sendButton'),
    console: $('#console'),
    welcome: $('#welcome'),
    autoScroll: $('#autoScrollButton'),
    copyLog: $('#copyLogButton'),
    copyAddr: $('#copyAddrButton'),
    clear: $('#clearButton'),
    logSearch: $('#logSearchInput'),
    levelPills: $$('#levelPills .seg-btn'),
    pillIndicator: $('#pillIndicator'),
    quickChips: $$('.quick-chips .chip-btn'),
    lineCount: $('#lineCount'),
    themeBtn: $('#themeButton'),
    statusLabel: $('#statusLabel'),
    statusHeading: $('#statusHeading'),
    statusDetail: $('#statusDetail'),
    settingsLockBadge: $('#settingsLockBadge'),
    uptime: $('#uptime'),
    address: $('#addressValue'),
    version: $('#versionValue'),
    protocolChip: $('#protocolChip'),
    metricsChip: $('#metricsChip'),
    tpsValue: $('#tpsValue'),
    msptValue: $('#msptValue'),
    threadsHint: $('#threadsHint'),
    storage: $('#storageSelect'),
    compression: $('#compressionSelect'),
    threads: $('#threadsInput'),
    compressionThreshold: $('#compressionThresholdInput'),
    compressionLevel: $('#compressionLevelInput'),
    skipIncompressible: $('#skipIncompressibleInput'),
    writerOffload: $('#writerOffloadInput'),
    batchLinger: $('#batchLingerInput'),
    maxConnections: $('#maxConnectionsInput'),
    lightingPool: $('#lightingPoolInput'),
    saveSettings: $('#saveSettingsButton'),
    snapshot: $('#snapshotButton'),
    footerHint: $('#footerHint'),
    toast: $('#toast'),
  };

  const phases = {
    stopped: { label: '중지됨', heading: '서버가 중지되어 있습니다', detail: '상단의 시작 버튼을 눌러 월드와 플러그인을 불러오세요.' },
    starting: { label: '시작 중', heading: 'Ferrite를 깨우는 중입니다', detail: '월드, 플러그인, 병렬 리전을 초기화하고 있습니다.' },
    running: { label: '실행 중', heading: '서버가 실행 중입니다', detail: '콘솔에서 명령을 실행할 수 있습니다.' },
    stopping: { label: '종료 중', heading: '안전하게 저장하는 중입니다', detail: '월드와 플레이어 데이터를 저장한 뒤 종료합니다.' },
  };

  function loadHistory() {
    try {
      const raw = JSON.parse(localStorage.getItem(STORAGE_HISTORY) || '[]');
      return Array.isArray(raw) ? raw.filter((v) => typeof v === 'string').slice(-200) : [];
    } catch { return []; }
  }

  const state = {
    phase: 'stopped',
    view: 'console',
    autoscroll: true,
    filterLevel: 'all',
    filterQuery: '',
    startedAt: null,
    history: loadHistory(),
    historyIndex: -1,
    draft: '',
    toastTimer: null,
    uptimeTimer: null,
    pendingLines: [],
    flushScheduled: false,
    totalLines: 0,
  };
  const welcomeHtml = el.welcome?.outerHTML ?? '';
  const maxLines = 2500;

  function moveIndicator(indicator, target, pad) {
    if (!indicator || !target) return;
    indicator.style.width = `${target.offsetWidth}px`;
    indicator.style.transform = `translateX(${target.offsetLeft - pad}px)`;
  }

  function setView(viewName) {
    const views = ['console', 'settings', 'dashboard', 'config', 'plugins', 'players', 'world'];
    state.view = views.includes(viewName) ? viewName : 'console';
    document.body.dataset.view = state.view;
    for (const view of views) {
      const id = `view${view[0].toUpperCase()}${view.slice(1)}`;
      document.getElementById(id)?.classList.toggle('active', state.view === view);
    }
    for (const tab of el.navTabs) {
      const active = tab.dataset.view === state.view;
      tab.classList.toggle('active', active);
      if (active) moveIndicator(el.navIndicator, tab, 3);
    }
    window.dispatchEvent(new CustomEvent('ferrite-view', { detail: state.view }));
    if (state.view === 'console' && state.phase === 'running') {
      el.command.focus();
    }
  }

  function applyTheme(theme) {
    const next = theme === 'light' ? 'light' : 'dark';
    document.body.dataset.theme = next;
    try { localStorage.setItem(STORAGE_THEME, next); } catch {}
  }

  function initTheme() {
    try {
      const saved = localStorage.getItem(STORAGE_THEME);
      if (saved === 'dark' || saved === 'light') { applyTheme(saved); return; }
    } catch {}
    applyTheme('dark');
  }

  function setAutoScroll(enabled) {
    state.autoscroll = Boolean(enabled);
    el.autoScroll.classList.toggle('active', state.autoscroll);
    el.autoScroll.setAttribute('aria-pressed', String(state.autoscroll));
    if (state.autoscroll) el.console.scrollTop = el.console.scrollHeight;
  }

  function setPhase(phase) {
    const copy = phases[phase] ?? phases.stopped;
    state.phase = phase;
    document.body.dataset.phase = phase;
    el.statusLabel.textContent = copy.label;
    if (el.statusHeading) el.statusHeading.textContent = copy.heading;
    if (el.statusDetail) el.statusDetail.textContent = copy.detail;

    const stopped = phase === 'stopped';
    const running = phase === 'running';
    el.start.disabled = !stopped;
    el.stop.disabled = stopped || phase === 'stopping';
    el.command.disabled = !running;
    el.send.disabled = !running;
    for (const chip of el.quickChips) chip.disabled = !running;

    if (el.settingsLockBadge) {
      el.settingsLockBadge.textContent = stopped ? '편집 가능' : '실행 중 잠김';
    }

    const controls = [
      el.storage, el.compression, el.threads, el.compressionThreshold,
      el.compressionLevel, el.skipIncompressible, el.writerOffload,
      el.batchLinger, el.maxConnections, el.lightingPool, el.saveSettings,
    ];
    for (const ctrl of controls) { if (ctrl) ctrl.disabled = !stopped; }

    if (running) {
      if (!state.startedAt) state.startedAt = Date.now();
      if (state.view === 'console') el.command.focus();
    } else {
      state.startedAt = null;
      el.uptime.textContent = '00:00:00';
    }
    window.FerriteI18n?.applyPhase(phase);
    refreshUptime();
  }

  function refreshUptime() {
    if (!state.startedAt) return;
    const elapsed = Math.max(0, Math.floor((Date.now() - state.startedAt) / 1000));
    const h = String(Math.floor(elapsed / 3600)).padStart(2, '0');
    const m = String(Math.floor((elapsed % 3600) / 60)).padStart(2, '0');
    const s = String(elapsed % 60).padStart(2, '0');
    el.uptime.textContent = `${h}:${m}:${s}`;
  }

  function errorText(e) { return typeof e === 'string' ? e : e?.message ?? String(e); }

  function toast(message) {
    el.toast.textContent = message;
    el.toast.classList.add('show');
    clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => el.toast.classList.remove('show'), 3200);
  }

  function classify(line) {
    const l = line.toLowerCase();
    if (line.startsWith('›')) return 'command';
    if (l.includes(' error ') || l.startsWith('error') || l.includes('failed')) return 'error';
    if (l.includes(' warn ') || l.startsWith('warn')) return 'warn';
    return 'info';
  }

  function matchesFilter(level, text) {
    if (state.filterLevel === 'error' && level !== 'error') return false;
    if (state.filterLevel === 'warn' && level !== 'warn' && level !== 'error') return false;
    if (state.filterQuery && !text.toLowerCase().includes(state.filterQuery)) return false;
    return true;
  }

  function updateLineCount(visible) {
    if (!el.lineCount) return;
    el.lineCount.textContent = (state.filterLevel === 'all' && !state.filterQuery)
      ? `${state.totalLines} lines`
      : `${visible} / ${state.totalLines} lines`;
  }

  function applyFiltersToDom() {
    let visible = 0;
    for (const row of el.console.children) {
      if (!row.classList.contains('line')) continue;
      const show = matchesFilter(row.dataset.level || 'info', row.textContent || '');
      row.classList.toggle('hidden', !show);
      if (show) visible += 1;
    }
    updateLineCount(visible);
  }

  function flushPendingLogs() {
    state.flushScheduled = false;
    if (!state.pendingLines.length) return;
    const batch = state.pendingLines.splice(0, state.pendingLines.length);
    el.welcome?.remove();

    const frag = document.createDocumentFragment();
    for (const line of batch) {
      const level = classify(line);
      const row = document.createElement('div');
      row.dataset.level = level;
      row.className = matchesFilter(level, line) ? `line ${level}` : `line ${level} hidden`;
      row.textContent = line;
      frag.appendChild(row);
    }
    el.console.appendChild(frag);
    while (el.console.children.length > maxLines) el.console.firstElementChild?.remove();

    state.totalLines = el.console.querySelectorAll('.line').length;
    const visible = (state.filterLevel === 'all' && !state.filterQuery)
      ? state.totalLines
      : el.console.querySelectorAll('.line:not(.hidden)').length;
    updateLineCount(visible);
    if (state.autoscroll) el.console.scrollTop = el.console.scrollHeight;
  }

  function appendLog(payload) {
    const text = String(payload ?? '').replace(/\u001b\[[0-9;]*m/g, '');
    if (!text) return;
    for (const line of text.split(/\r?\n/)) { if (line) state.pendingLines.push(line); }
    if (!state.flushScheduled && state.pendingLines.length) {
      state.flushScheduled = true;
      requestAnimationFrame(flushPendingLogs);
    }
  }

  function clearLog() {
    state.pendingLines.length = 0;
    state.totalLines = 0;
    el.console.innerHTML = welcomeHtml;
    el.welcome = $('#welcome');
    el.statusHeading = $('#statusHeading');
    el.statusDetail = $('#statusDetail');
    el.console.scrollTop = 0;
    updateLineCount(0);
    setPhase(state.phase);
  }

  async function copyVisibleLog() {
    const lines = [];
    for (const row of el.console.children) {
      if (row.classList.contains('line') && !row.classList.contains('hidden')) lines.push(row.textContent || '');
    }
    if (!lines.length) { toast('복사할 로그가 없습니다.'); return; }
    try {
      await navigator.clipboard.writeText(lines.join('\n'));
      toast(`${lines.length}줄의 로그를 복사했습니다.`);
    } catch { toast('클립보드 복사에 실패했습니다.'); }
  }

  function showStartError(failure) {
    const box = document.getElementById('startError');
    if (!box) return;
    const f = typeof failure === 'string' ? { title: failure, hint: '', detail: '' } : (failure || {});
    document.getElementById('startErrorTitle').textContent = f.title || '서버를 시작하지 못했습니다.';
    document.getElementById('startErrorHint').textContent = f.hint || '';
    const detail = document.getElementById('startErrorDetail');
    detail.textContent = f.detail || '';
    detail.parentElement.hidden = !f.detail;
    box.hidden = false;
    appendLog(`ERROR ${f.title || ''} ${f.hint || ''}`.trim());
  }
  function hideStartError() {
    const box = document.getElementById('startError');
    if (box) box.hidden = true;
  }
  document.getElementById('startErrorClose')?.addEventListener('click', hideStartError);

  async function start() {
    if (state.phase !== 'stopped') return;
    hideStartError();
    setPhase('starting');
    setView('console');
    const p = (input, fallback) => { const n = Number.parseInt(input?.value ?? '', 10); return Number.isFinite(n) ? n : fallback; };
    const options = {
      storage: el.storage?.value || 'fworld',
      compression: el.compression?.value || 'auto',
      threads: Math.max(0, p(el.threads, 0)),
      compressionThreshold: p(el.compressionThreshold, 256),
      compressionLevel: p(el.compressionLevel, 6),
      skipIncompressible: el.skipIncompressible ? Boolean(el.skipIncompressible.checked) : true,
      writerOffloadBytes: Math.max(0, p(el.writerOffload, 4096)),
      batchLingerMs: Math.max(0, p(el.batchLinger, 2)),
      maxConnections: Math.max(0, p(el.maxConnections, 4096)),
      lightingPool: Boolean(el.lightingPool?.checked),
    };
    try { await invoke('start_server', { options }); }
    catch (err) { setPhase('stopped'); showStartError(errorText(err)); }
  }

  async function stop() {
    if (state.phase !== 'running' && state.phase !== 'starting') return;
    setPhase('stopping');
    try { await invoke('stop_server'); }
    catch (err) { setPhase('running'); toast(errorText(err)); }
  }

  async function sendCommand(override) {
    const command = (typeof override === 'string' ? override : el.command.value).trim();
    if (!command || state.phase !== 'running') return;
    if (state.history.at(-1) !== command) {
      state.history.push(command);
      if (state.history.length > 200) state.history.shift();
      try { localStorage.setItem(STORAGE_HISTORY, JSON.stringify(state.history)); } catch {}
    }
    state.historyIndex = -1;
    state.draft = '';
    appendLog(`› ${command}`);
    if (typeof override !== 'string') el.command.value = '';
    el.command.focus();
    try { await invoke('send_command', { command }); }
    catch (err) { toast(errorText(err)); }
  }

  function showHistory(dir) {
    if (!state.history.length) return;
    if (dir < 0) {
      if (state.historyIndex === -1) { state.draft = el.command.value; state.historyIndex = state.history.length - 1; }
      else { state.historyIndex = Math.max(0, state.historyIndex - 1); }
      el.command.value = state.history[state.historyIndex] ?? '';
    } else if (state.historyIndex !== -1) {
      state.historyIndex += 1;
      if (state.historyIndex >= state.history.length) { state.historyIndex = -1; el.command.value = state.draft; }
      else { el.command.value = state.history[state.historyIndex] ?? ''; }
    }
    el.command.setSelectionRange(el.command.value.length, el.command.value.length);
  }

  async function closeWindow() {
    try { await invoke('request_close'); }
    catch (err) { toast(errorText(err)); appWindow?.close?.(); }
  }

  el.start.addEventListener('click', start);
  el.stop.addEventListener('click', stop);
  for (const tab of el.navTabs) tab.addEventListener('click', () => setView(tab.dataset.view));
  el.commandForm.addEventListener('submit', (e) => { e.preventDefault(); sendCommand(); });
  el.clear.addEventListener('click', clearLog);
  el.copyLog.addEventListener('click', copyVisibleLog);
  el.copyAddr?.addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(el.address.textContent || ''); toast('서버 주소를 복사했습니다.'); }
    catch { toast('복사에 실패했습니다.'); }
  });
  el.autoScroll.addEventListener('click', () => setAutoScroll(!state.autoscroll));
  el.themeBtn.addEventListener('click', () => applyTheme(document.body.dataset.theme === 'dark' ? 'light' : 'dark'));

  el.console.addEventListener('scroll', () => {
    const dist = el.console.scrollHeight - el.console.scrollTop - el.console.clientHeight;
    if (dist > 36 && state.autoscroll) setAutoScroll(false);
    else if (dist <= 8 && !state.autoscroll) setAutoScroll(true);
  });

  el.logSearch.addEventListener('input', () => {
    state.filterQuery = el.logSearch.value.trim().toLowerCase();
    applyFiltersToDom();
  });

  for (const pill of el.levelPills) {
    pill.addEventListener('click', () => {
      state.filterLevel = pill.dataset.level || 'all';
      for (const p of el.levelPills) p.classList.toggle('active', p === pill);
      moveIndicator(el.pillIndicator, pill, 2);
      applyFiltersToDom();
    });
  }

  for (const chip of el.quickChips) {
    chip.addEventListener('click', () => { if (chip.dataset.cmd) sendCommand(chip.dataset.cmd); });
  }

  $('#minimizeButton').addEventListener('click', () => appWindow?.minimize?.());
  $('#maximizeButton').addEventListener('click', () => appWindow?.toggleMaximize?.());
  $('#closeButton').addEventListener('click', closeWindow);
  $('.topbar').addEventListener('dblclick', (e) => {
    if (!e.target.closest('button, nav')) appWindow?.toggleMaximize?.();
  });

  document.addEventListener('keydown', (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') { e.preventDefault(); clearLog(); }
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault(); setView('console'); el.logSearch.focus(); el.logSearch.select();
    } else if (e.key === 'Escape' && document.activeElement === el.logSearch) {
      el.logSearch.value = ''; state.filterQuery = ''; applyFiltersToDom(); el.command.focus();
    }
  });

  el.command.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowUp') { e.preventDefault(); showHistory(-1); }
    else if (e.key === 'ArrowDown') { e.preventDefault(); showHistory(1); }
  });

  window.addEventListener('resize', () => {
    moveIndicator(el.navIndicator, el.navTabs.find((t) => t.classList.contains('active')), 3);
    moveIndicator(el.pillIndicator, el.levelPills.find((p) => p.classList.contains('active')), 2);
  });

  listen('server-log', (e) => appendLog(e.payload)).catch(() => {});
  listen('server-started', () => {
    setPhase('running');
    window.dispatchEvent(new CustomEvent('ferrite-server', { detail: 'started' }));
  }).catch(() => {});
  listen('server-error', (e) => showStartError(e.payload)).catch(() => {});
  listen('server-stopped', () => {
    setPhase('stopped');
    appendLog('서버가 종료되었습니다.');
    window.dispatchEvent(new CustomEvent('ferrite-server', { detail: 'stopped' }));
  }).catch(() => {});
  listen('server-metrics', (e) => {
    const m = e.payload;
    if (!m || !el.metricsChip) return;
    el.metricsChip.hidden = false;
    if (typeof m.tps === 'number' && el.tpsValue) el.tpsValue.textContent = m.tps.toFixed(1);
    if (typeof m.mspt === 'number' && el.msptValue) el.msptValue.textContent = `${m.mspt.toFixed(1)}ms`;
  }).catch(() => {});

  initTheme();
  requestAnimationFrame(() => {
    moveIndicator(el.navIndicator, el.navTabs[0], 3);
    moveIndicator(el.pillIndicator, el.levelPills[0], 2);
  });
  state.uptimeTimer = setInterval(refreshUptime, 1000);

  invoke('server_info').then((info) => {
    if (!info) return;
    el.address.textContent = info.address;
    el.version.textContent = info.version;
    if (el.protocolChip) el.protocolChip.textContent = `#${info.protocol}`;
    if (el.storage && info.storage) el.storage.value = info.storage;
    if (el.compression && info.compression) el.compression.value = info.compression;
    if (el.threads) {
      el.threads.value = String(info.threads ?? 0);
      if (info.availableThreads && el.threadsHint) {
        el.threadsHint.textContent = `0 = 자동 감지 (현재 ${info.availableThreads}코어)`;
      }
    }
    if (el.compressionThreshold && info.compressionThreshold !== undefined) el.compressionThreshold.value = String(info.compressionThreshold);
    if (el.compressionLevel && info.compressionLevel !== undefined) el.compressionLevel.value = String(info.compressionLevel);
    if (el.skipIncompressible && info.skipIncompressible !== undefined) el.skipIncompressible.checked = Boolean(info.skipIncompressible);
    if (el.writerOffload && info.writerOffloadBytes !== undefined) el.writerOffload.value = String(info.writerOffloadBytes);
    if (el.batchLinger && info.batchLingerMs !== undefined) el.batchLinger.value = String(info.batchLingerMs);
    if (el.maxConnections && info.maxConnections !== undefined) el.maxConnections.value = String(info.maxConnections);
    if (el.lightingPool) el.lightingPool.checked = Boolean(info.lightingPool);
    if (el.footerHint) el.footerHint.textContent = `Minecraft Java 26.3 · protocol ${info.protocol}`;
    if (info.logLanguage && !window.FerriteI18n?.saved?.()) {
      window.FerriteI18n?.applyLang(info.logLanguage, false);
    }
  }).catch(() => {});

  function fillWorldSettings(config) {
    if (!config) return;
    const set = (id, value) => {
      const node = document.getElementById(id);
      if (!node || value === undefined || value === null) return;
      if (node.type === 'checkbox') node.checked = Boolean(value);
      else node.value = String(value);
    };
    set('motdInput', config.motd);
    set('maxPlayersInput', config['max-players']);
    set('viewDistanceInput', config['view-distance']);
    set('difficultySelect', config.difficulty ?? 2);
    set('gamemodeSelect', config.gamemode);
    set('onlineModeInput', config['online-mode']);
    set('whitelistInput', config.whitelist);
    set('generatorSelect', config.generator);
    set('worldPathInput', config.world);
    set('backupIntervalInput', config['backup-interval-mins']);
  }

  async function loadWorldSettings() {
    try {
      const config = await invoke('read_config_values');
      fillWorldSettings(config);
    } catch (err) {
      toast(errorText(err));
    }
  }

  if (el.saveSettings) {
    el.saveSettings.addEventListener('click', async () => {
      const p = (input, fallback) => {
        if (!input) return fallback;
        const v = Number.parseInt(input.value, 10);
        return Number.isFinite(v) ? v : fallback;
      };
      const options = {
        storage: el.storage?.value || 'fworld',
        compression: el.compression?.value || 'auto',
        threads: Math.max(0, p(el.threads, 0)),
        compressionThreshold: p(el.compressionThreshold, 256),
        compressionLevel: p(el.compressionLevel, 6),
        skipIncompressible: el.skipIncompressible ? Boolean(el.skipIncompressible.checked) : true,
        writerOffloadBytes: Math.max(0, p(el.writerOffload, 4096)),
        batchLingerMs: Math.max(0, p(el.batchLinger, 2)),
        maxConnections: Math.max(0, p(el.maxConnections, 4096)),
        lightingPool: Boolean(el.lightingPool?.checked),
      };
      const updates = {
        motd: document.getElementById('motdInput')?.value ?? '',
        'max-players': Math.max(1, p(document.getElementById('maxPlayersInput'), 20)),
        'view-distance': Math.max(2, Math.min(32, p(document.getElementById('viewDistanceInput'), 10))),
        difficulty: Math.max(0, Math.min(3, p(document.getElementById('difficultySelect'), 2))),
        gamemode: document.getElementById('gamemodeSelect')?.value ?? 'survival',
        'online-mode': Boolean(document.getElementById('onlineModeInput')?.checked),
        whitelist: Boolean(document.getElementById('whitelistInput')?.checked),
        generator: document.getElementById('generatorSelect')?.value ?? 'rust',
        world: document.getElementById('worldPathInput')?.value || 'world',
        'backup-interval-mins': Math.max(0, p(document.getElementById('backupIntervalInput'), 0)),
        ...(window.__ferriteFullConfigUpdates?.() ?? {}),
      };
      try {
        await invoke('save_settings', { options });
        await invoke('save_config_values', { updates });
        toast('설정이 ferrite.toml에 저장되었습니다.');
      } catch (err) {
        toast(errorText(err));
      }
    });
  }

  document.getElementById('reloadConfigButton')?.addEventListener('click', loadWorldSettings);
  loadWorldSettings();

  if (el.snapshot) {
    el.snapshot.addEventListener('click', async () => {
      try {
        const path = await invoke('create_snapshot');
        toast(`스냅샷 저장 완료: ${path}`);
      } catch (err) {
        toast(errorText(err));
      }
    });
  }

  setPhase('stopped');
  // The webview can be reloaded while the Rust server keeps running. Recover the live
  // phase and uptime instead of showing a stopped server with an enabled Start button.
  invoke('dashboard_snapshot').then((dashboard) => {
    if (!dashboard?.running) return;
    const uptime = Number(dashboard.uptimeSecs);
    if (Number.isFinite(uptime) && uptime > 0) state.startedAt = Date.now() - uptime * 1000;
    setPhase('running');
  }).catch(() => {});
})();
