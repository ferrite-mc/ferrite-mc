// Live multi-language UI translation engine (ko, en, ja, zh, es) synced with Rust log_i18n.
(() => {
  const STORAGE_LANG = 'ferrite-ui-lang';

  const DICT = {
    ko: {
      tabConsole: '콘솔', tabDashboard: '대시보드', tabSettings: '설정', tabConfig: '고급',
      start: '시작', stop: '중지',
      stopped: '중지됨', starting: '시작 중', running: '실행 중', stopping: '종료 중',
      welcomeH: '서버가 중지되어 있습니다',
      welcomeP: '상단의 <b>시작</b> 버튼을 눌러 월드와 플러그인을 불러오세요.',
      searchPh: '검색 (Ctrl+F)', filterAll: '전체', autoScroll: '자동', copy: '복사', clear: '지우기',
      cmdPh: '서버 명령어를 입력하세요...', send: '전송',
      logHint: '↑/↓ 기록 · Ctrl+F 검색',
      settingsH: '런타임 및 엔진 설정',
      settingsP: '서버가 중지된 상태에서 변경할 수 있으며, 다음 시작 시 즉시 적용됩니다.',
      snapshot: '스냅샷 백업', saveSettings: '설정 저장', editable: '편집 가능', locked: '실행 중 (잠금)',
      cardStorage: '스토리지 · 멀티스레딩', cardNet: '네트워크 파이프라인',
      lblLang: 'UI · 콘솔 로그 언어', subLang: 'GUI와 서버 로그 언어를 즉시 함께 전환합니다',
      lblStorage: '월드 저장 백엔드', subStorage: '기본 .fworld RAM-Blob 또는 표준 Anvil MCA',
      lblCompression: '청크 압축 방식', subCompression: '저장소 압축 코덱 선택',
      lblThreads: '워커 스레드 수',
      lblLight: '병렬 라이팅 풀', subLight: 'ScalableLux 스타일 멀티스레드 조명 계산',
      lblGpu: 'GPU 가속 (월드젠 · 폭발)', subGpu: 'wgpu 컴퓨트 셰이더 사용 · 끄면 CPU/AVX2 폴백 (실시간 전환)',
      lblThreshold: '압축 임계값 (Bytes)', subThreshold: '-1 = 끔, 0 = 모든 패킷 압축',
      lblLevel: 'libdeflate 압축 레벨', subLevel: '1 (최고 속도) ~ 12 (최대 압축)',
      lblSkip: '비압축 패킷 폴백', subSkip: '압축 시 오히려 커지는 패킷은 원본 전송',
      lblOffload: '배치 오프로드 기준 (B)', subOffload: '기준 이상 배치를 블로킹 풀로 오프로드',
      lblLinger: '배칭 대기 시간 (ms)', subLinger: '소형 패킷 병합 대기 (0..100 ms)',
      lblMax: '최대 TCP 연결', subMax: '0 = 무제한',
      kpiTps: 'TPS (5s)', kpiMspt: 'MSPT 평균', kpiP95: 'MSPT p95 / p99', kpiConns: '접속자',
      kpiNet: '수신 / 송신', kpiGen: '월드젠 속도',
      chartTps: 'TPS', chartMspt: 'MSPT (평균 · p95 · p99)', chartNet: '네트워크 (KB/s, 수신 / 송신)',
      chartGen: '월드젠 (청크/s · 청크당 ms)',
      cfgH: '고급 설정 (ferrite.toml)',
      cfgP: '월드 시드, 시야 거리, 최대 인원, MOTD, 온라인 모드, RCON 등 모든 설정을 직접 편집합니다. 저장 시 형식을 검증하고 ferrite.toml.bak을 남깁니다.',
      cfgReload: '다시 불러오기', cfgSave: '저장',
      toastLang: '언어가 한국어(KO)로 전환되었습니다.',
    },
    en: {
      tabConsole: 'Console', tabDashboard: 'Dashboard', tabSettings: 'Settings', tabConfig: 'Advanced',
      start: 'Start', stop: 'Stop',
      stopped: 'Stopped', starting: 'Starting', running: 'Running', stopping: 'Stopping',
      welcomeH: 'Server is stopped',
      welcomeP: 'Click <b>Start</b> above to load the world and plugins.',
      searchPh: 'Search (Ctrl+F)', filterAll: 'All', autoScroll: 'Auto', copy: 'Copy', clear: 'Clear',
      cmdPh: 'Enter a server command...', send: 'Send',
      logHint: '↑/↓ history · Ctrl+F search',
      settingsH: 'Runtime & engine settings',
      settingsP: 'Editable while stopped; applied immediately on the next launch.',
      snapshot: 'Snapshot', saveSettings: 'Save Settings', editable: 'Editable', locked: 'Running (Locked)',
      cardStorage: 'Storage · Multithreading', cardNet: 'Network Pipeline',
      lblLang: 'UI & Console Language', subLang: 'Switches both the GUI and live server log language',
      lblStorage: 'World storage backend', subStorage: 'Default .fworld RAM blob or standard Anvil MCA',
      lblCompression: 'Chunk compression', subCompression: 'Storage compression codec',
      lblThreads: 'Worker threads',
      lblLight: 'Parallel lighting pool', subLight: 'ScalableLux-style multithreaded chunk relighting',
      lblGpu: 'GPU Acceleration (Worldgen · TNT)', subGpu: 'Uses wgpu compute shaders · off = CPU/AVX2 fallback (live)',
      lblThreshold: 'Compression threshold (bytes)', subThreshold: '-1 = off, 0 = compress every packet',
      lblLevel: 'libdeflate level', subLevel: '1 (fastest) to 12 (max compression)',
      lblSkip: 'Incompressible fallback', subSkip: 'Send the packet uncompressed when compression would grow it',
      lblOffload: 'Batch offload threshold (B)', subOffload: 'Offload batches at or above this size to the blocking pool',
      lblLinger: 'Batch linger (ms)', subLinger: 'Coalesce small packets for this long (0..100 ms)',
      lblMax: 'Max TCP connections', subMax: '0 = unlimited',
      kpiTps: 'TPS (5s)', kpiMspt: 'MSPT Avg', kpiP95: 'MSPT p95 / p99', kpiConns: 'Connections',
      kpiNet: 'RX / TX', kpiGen: 'Worldgen Rate',
      chartTps: 'TPS', chartMspt: 'MSPT (avg · p95 · p99)', chartNet: 'Network (KB/s, RX / TX)',
      chartGen: 'Worldgen (chunks/s · ms/chunk)',
      cfgH: 'Advanced Config (ferrite.toml)',
      cfgP: 'Edit world seed, view distance, max players, MOTD, online mode, RCON and every other setting directly. Syntax is validated on save and a ferrite.toml.bak backup is kept.',
      cfgReload: 'Reload', cfgSave: 'Save',
      toastLang: 'Language switched to English (EN).',
    },
    ja: {
      tabConsole: 'コンソール', tabDashboard: 'ダッシュボード', tabSettings: '設定', tabConfig: '詳細',
      start: '起動', stop: '停止',
      stopped: '停止中', starting: '起動中', running: '稼働中', stopping: '終了中',
      welcomeH: 'サーバーは停止しています',
      welcomeP: '上部の <b>起動</b> ボタンを押してワールドとプラグインを読み込みます。',
      searchPh: '検索 (Ctrl+F)', filterAll: 'すべて', autoScroll: '自動', copy: 'コピー', clear: '消去',
      cmdPh: 'サーバーコマンドを入力...', send: '送信',
      logHint: '↑/↓ 履歴 · Ctrl+F 検索',
      settingsH: 'ランタイム・エンジン設定',
      settingsP: 'サーバー停止中に編集でき、次回起動時に反映されます。',
      snapshot: 'スナップショット', saveSettings: '設定を保存', editable: '編集可能', locked: '稼働中 (ロック)',
      cardStorage: 'ストレージ・マルチスレッド', cardNet: 'ネットワークパイプライン',
      lblLang: 'UI・コンソール言語', subLang: 'GUIとサーバーログの言語を即座に切り替えます',
      lblStorage: 'ワールド保存バックエンド', subStorage: '標準 .fworld RAM-Blob または Anvil MCA',
      lblCompression: 'チャンク圧縮方式', subCompression: 'ストレージ圧縮コーデック',
      lblThreads: 'ワーカースレッド数',
      lblLight: '並列ライティングプール', subLight: 'ScalableLux 方式のマルチスレッド照明計算',
      lblGpu: 'GPU アクセラレーション (生成・爆発)', subGpu: 'wgpu コンピュートシェーダー · オフ時は CPU/AVX2 フォールバック (リアルタイム)',
      lblThreshold: '圧縮しきい値 (バイト)', subThreshold: '-1 = オフ、0 = 全パケットを圧縮',
      lblLevel: 'libdeflate 圧縮レベル', subLevel: '1 (最速) ～ 12 (最大圧縮)',
      lblSkip: '非圧縮フォールバック', subSkip: '圧縮でサイズが増えるパケットは元のまま送信',
      lblOffload: 'バッチオフロード基準 (B)', subOffload: 'このサイズ以上のバッチをブロッキングプールへ',
      lblLinger: 'バッチ待機時間 (ms)', subLinger: '小パケットの合流待ち (0..100 ms)',
      lblMax: '最大 TCP 接続数', subMax: '0 = 無制限',
      kpiTps: 'TPS (5秒)', kpiMspt: 'MSPT 平均', kpiP95: 'MSPT p95 / p99', kpiConns: '接続数',
      kpiNet: '受信 / 送信', kpiGen: 'ワールド生成速度',
      chartTps: 'TPS', chartMspt: 'MSPT (平均 · p95 · p99)', chartNet: 'ネットワーク (KB/s、受信 / 送信)',
      chartGen: 'ワールド生成 (チャンク/s · ms/チャンク)',
      cfgH: '詳細設定 (ferrite.toml)',
      cfgP: 'ワールドシード、視界距離、最大人数、MOTD、オンラインモード、RCON などを直接編集します。保存前に構文検証し ferrite.toml.bak を残します。',
      cfgReload: '再読込', cfgSave: '保存',
      toastLang: '言語を日本語 (JA) に切り替えました。',
    },
    zh: {
      tabConsole: '控制台', tabDashboard: '仪表盘', tabSettings: '设置', tabConfig: '高级',
      start: '启动', stop: '停止',
      stopped: '已停止', starting: '启动中', running: '运行中', stopping: '停止中',
      welcomeH: '服务器已停止',
      welcomeP: '点击顶部 <b>启动</b> 按钮加载世界与插件。',
      searchPh: '搜索 (Ctrl+F)', filterAll: '全部', autoScroll: '自动', copy: '复制', clear: '清空',
      cmdPh: '输入服务器命令...', send: '发送',
      logHint: '↑/↓ 历史 · Ctrl+F 搜索',
      settingsH: '运行时与引擎设置',
      settingsP: '服务器停止时可编辑，保存后下次启动生效。',
      snapshot: '快照备份', saveSettings: '保存设置', editable: '可编辑', locked: '运行中 (锁定)',
      cardStorage: '存储 · 多线程', cardNet: '网络管线',
      lblLang: '界面与控制台语言', subLang: '同时切换 GUI 与实时服务器日志语言',
      lblStorage: '世界存储后端', subStorage: '默认 .fworld 内存 Blob 或标准 Anvil MCA',
      lblCompression: '区块压缩方式', subCompression: '存储压缩编解码器',
      lblThreads: '工作线程数',
      lblLight: '并行光照池', subLight: 'ScalableLux 风格多线程光照计算',
      lblGpu: 'GPU 加速 (世界生成 · 爆炸)', subGpu: '使用 wgpu 计算着色器 · 关闭回退 CPU/AVX2 (实时切换)',
      lblThreshold: '压缩阈值 (字节)', subThreshold: '-1 = 关闭，0 = 压缩所有数据包',
      lblLevel: 'libdeflate 压缩级别', subLevel: '1 (最快) ～ 12 (最大压缩)',
      lblSkip: '不可压缩回退', subSkip: '压缩后反而变大的数据包按原样发送',
      lblOffload: '批量卸载阈值 (B)', subOffload: '达到此大小的批次移交阻塞线程池',
      lblLinger: '批处理等待 (ms)', subLinger: '合并小数据包的等待时间 (0..100 ms)',
      lblMax: '最大 TCP 连接数', subMax: '0 = 无限制',
      kpiTps: 'TPS (5秒)', kpiMspt: 'MSPT 平均', kpiP95: 'MSPT p95 / p99', kpiConns: '在线连接',
      kpiNet: '接收 / 发送', kpiGen: '区块生成速度',
      chartTps: 'TPS', chartMspt: 'MSPT (平均 · p95 · p99)', chartNet: '网络 (KB/s，接收 / 发送)',
      chartGen: '区块生成 (区块/s · 毫秒/区块)',
      cfgH: '高级配置 (ferrite.toml)',
      cfgP: '直接编辑世界种子、视距、最大人数、MOTD、在线模式、RCON 等所有设置。保存前验证语法并保留 ferrite.toml.bak 备份。',
      cfgReload: '重新加载', cfgSave: '保存',
      toastLang: '语言已切换为中文 (ZH)。',
    },
    es: {
      tabConsole: 'Consola', tabDashboard: 'Panel', tabSettings: 'Ajustes', tabConfig: 'Avanzado',
      start: 'Iniciar', stop: 'Detener',
      stopped: 'Detenido', starting: 'Iniciando', running: 'En línea', stopping: 'Deteniendo',
      welcomeH: 'El servidor está detenido',
      welcomeP: 'Pulsa <b>Iniciar</b> arriba para cargar el mundo y los plugins.',
      searchPh: 'Buscar (Ctrl+F)', filterAll: 'Todo', autoScroll: 'Auto', copy: 'Copiar', clear: 'Limpiar',
      cmdPh: 'Escribe un comando del servidor...', send: 'Enviar',
      logHint: '↑/↓ historial · Ctrl+F buscar',
      settingsH: 'Ajustes de motor y ejecución',
      settingsP: 'Editable mientras está detenido; se aplica en el próximo inicio.',
      snapshot: 'Copia', saveSettings: 'Guardar ajustes', editable: 'Editable', locked: 'En línea (Bloqueado)',
      cardStorage: 'Almacenamiento · Hilos', cardNet: 'Canal de red',
      lblLang: 'Idioma de UI y consola', subLang: 'Cambia al instante la interfaz y los registros del servidor',
      lblStorage: 'Backend de almacenamiento', subStorage: 'Blob .fworld en RAM o Anvil MCA estándar',
      lblCompression: 'Compresión de chunks', subCompression: 'Códec de compresión de almacenamiento',
      lblThreads: 'Hilos de trabajo',
      lblLight: 'Pool de iluminación paralela', subLight: 'Cálculo de luz multihilo estilo ScalableLux',
      lblGpu: 'Aceleración GPU (mundo · TNT)', subGpu: 'Shaders wgpu · apagado = CPU/AVX2 (en vivo)',
      lblThreshold: 'Umbral de compresión (bytes)', subThreshold: '-1 = apagado, 0 = comprimir todos los paquetes',
      lblLevel: 'Nivel libdeflate', subLevel: '1 (más rápido) a 12 (máxima compresión)',
      lblSkip: 'Fallback incompresible', subSkip: 'Envía el paquete sin comprimir si la compresión lo agranda',
      lblOffload: 'Umbral de lote (B)', subOffload: 'Envía lotes de este tamaño o mayores al pool bloqueante',
      lblLinger: 'Espera de lote (ms)', subLinger: 'Agrupa paquetes pequeños durante este tiempo (0..100 ms)',
      lblMax: 'Conexiones TCP máximas', subMax: '0 = ilimitadas',
      kpiTps: 'TPS (5 s)', kpiMspt: 'MSPT medio', kpiP95: 'MSPT p95 / p99', kpiConns: 'Conexiones',
      kpiNet: 'RX / TX', kpiGen: 'Generación del mundo',
      chartTps: 'TPS', chartMspt: 'MSPT (medio · p95 · p99)', chartNet: 'Red (KB/s, RX / TX)',
      chartGen: 'Generación (chunks/s · ms/chunk)',
      cfgH: 'Configuración avanzada (ferrite.toml)',
      cfgP: 'Edita semilla, distancia de vista, máximo de jugadores, MOTD, modo online, RCON y todo lo demás directamente. Se valida antes de guardar y se crea ferrite.toml.bak.',
      cfgReload: 'Recargar', cfgSave: 'Guardar',
      toastLang: 'Idioma cambiado a Español (ES).',
    },
  };

  let active = null;

  const text = (selector, value) => {
    const node = document.querySelector(selector);
    if (node && value != null) node.textContent = value;
  };
  const html = (selector, value) => {
    const node = document.querySelector(selector);
    if (node && value != null) node.innerHTML = value;
  };
  const placeholder = (selector, value) => {
    const node = document.querySelector(selector);
    if (node && value != null) node.placeholder = value;
  };
  const select = (selector, value) => {
    const node = document.querySelector(selector);
    if (node && value != null && node.value !== value) node.value = value;
  };

  function saved() {
    try { return localStorage.getItem(STORAGE_LANG); } catch (_) { return null; }
  }

  function resolveLang(code) {
    if (!code || code === 'auto') {
      const nav = (navigator.language || 'ko').slice(0, 2).toLowerCase();
      return DICT[nav] ? nav : 'en';
    }
    return DICT[code] ? code : 'ko';
  }

  function applyPhase(phase) {
    if (!active) return;
    const t = DICT[active];
    text('#statusLabel', t[phase] || t.stopped);
    text('#settingsLockBadge', phase === 'stopped' ? t.editable : t.locked);
    if (phase === 'stopped') {
      text('#statusHeading', t.welcomeH);
      html('#statusDetail', t.welcomeP);
    }
  }

  function applyLang(rawCode, notify = false) {
    const lang = resolveLang(rawCode);
    const t = DICT[lang];
    active = lang;
    document.documentElement.lang = lang;
    try { localStorage.setItem(STORAGE_LANG, rawCode || lang); } catch (_) {}

    text('.dock-tab[data-view="console"]', t.tabConsole);
    text('.dock-tab[data-view="dashboard"]', t.tabDashboard);
    text('.dock-tab[data-view="settings"]', t.tabSettings);
    text('.dock-tab[data-view="config"]', t.tabConfig);
    text('#startButton span', t.start);
    text('#stopButton span', t.stop);

    placeholder('#logSearchInput', t.searchPh);
    text('#levelPills .seg-btn[data-level="all"]', t.filterAll);
    const autoSpan = document.querySelector('#autoScrollButton > span:last-child');
    if (autoSpan) autoSpan.textContent = t.autoScroll;
    text('#copyLogButton', t.copy);
    text('#clearButton', t.clear);
    placeholder('#commandInput', t.cmdPh);
    const send = document.querySelector('#sendButton');
    if (send) send.innerHTML = `${t.send} <kbd>↵</kbd>`;
    text('#logHint', t.logHint);

    text('#viewSettings .settings-head h2', t.settingsH);
    text('#viewSettings .settings-head p', t.settingsP);
    text('#snapshotButton', t.snapshot);
    text('#saveSettingsButton', t.saveSettings);

    const cards = document.querySelectorAll('#viewSettings .bento-card h3');
    if (cards[0]) cards[0].textContent = t.cardStorage;
    if (cards[1]) cards[1].textContent = t.cardNet;

    text('label[for="logLanguageSelect"]', t.lblLang);
    text('#logLangSub', t.subLang);
    text('label[for="storageSelect"]', t.lblStorage);
    text('label[for="storageSelect"] + span', t.subStorage);
    text('label[for="compressionSelect"]', t.lblCompression);
    text('label[for="compressionSelect"] + span', t.subCompression);
    text('label[for="threadsInput"]', t.lblThreads);
    text('label[for="lightingPoolInput"]', t.lblLight);
    text('label[for="lightingPoolInput"] + span', t.subLight);
    text('label[for="gpuAccelInput"]', t.lblGpu);
    text('label[for="gpuAccelInput"] + span', t.subGpu);

    text('label[for="compressionThresholdInput"]', t.lblThreshold);
    text('label[for="compressionThresholdInput"] + span', t.subThreshold);
    text('label[for="compressionLevelInput"]', t.lblLevel);
    text('label[for="compressionLevelInput"] + span', t.subLevel);
    text('label[for="skipIncompressibleInput"]', t.lblSkip);
    text('label[for="skipIncompressibleInput"] + span', t.subSkip);
    text('label[for="writerOffloadInput"]', t.lblOffload);
    text('label[for="writerOffloadInput"] + span', t.subOffload);
    text('label[for="batchLingerInput"]', t.lblLinger);
    text('label[for="batchLingerInput"] + span', t.subLinger);
    text('label[for="maxConnectionsInput"]', t.lblMax);
    text('label[for="maxConnectionsInput"] + span', t.subMax);

    const kpis = document.querySelectorAll('#viewDashboard .kpi span');
    [t.kpiTps, t.kpiMspt, t.kpiP95, t.kpiConns, t.kpiNet, t.kpiGen].forEach((label, i) => {
      if (kpis[i]) kpis[i].textContent = label;
    });
    const charts = document.querySelectorAll('#viewDashboard .chart-card h3');
    [t.chartTps, t.chartMspt, t.chartNet, t.chartGen].forEach((label, i) => {
      if (charts[i]) charts[i].textContent = label;
    });

    text('#viewConfig .settings-head h2', t.cfgH);
    text('#viewConfig .settings-head p', t.cfgP);
    text('#configReload', t.cfgReload);
    text('#configSave', t.cfgSave);

    select('#uiLangSelect', lang);
    select('#logLanguageSelect', rawCode || lang);
    applyPhase(document.body.dataset.phase || 'stopped');

    if (notify) {
      const toast = document.querySelector('#toast');
      if (toast) {
        toast.textContent = t.toastLang;
        toast.classList.add('show');
        clearTimeout(window.__ferriteLangToast);
        window.__ferriteLangToast = setTimeout(() => toast.classList.remove('show'), 2200);
      }
    }
  }

  async function onLangChange(code) {
    applyLang(code, true);
    const invoke = window.__TAURI__?.core?.invoke;
    if (!invoke) return;
    try { await invoke('set_log_language', { lang: code }); } catch (_) {}
  }

  window.FerriteI18n = { applyLang, applyPhase, resolveLang, saved, current: () => active };

  document.addEventListener('DOMContentLoaded', () => {
    document.querySelector('#uiLangSelect')?.addEventListener('change', (e) => onLangChange(e.target.value));
    document.querySelector('#logLanguageSelect')?.addEventListener('change', (e) => onLangChange(e.target.value));
    const stored = saved();
    if (stored) applyLang(stored, false);
  });
})();
