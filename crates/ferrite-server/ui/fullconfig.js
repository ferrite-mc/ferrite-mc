// Data-driven editor for every remaining ferrite.toml key. The hand-written Settings cards
// cover the common keys; this schema renders the rest and reads/writes them through the
// generic read_config_values / save_config_values commands (dotted keys = TOML sections).
(() => {
  const invoke = window.__TAURI__?.core?.invoke;
  const mount = document.getElementById('fullConfigMount');
  if (!invoke || !mount) return;

  const num = (key, label, hint, min, max, step) => ({ key, label, hint, type: 'number', min, max, step });
  const bool = (key, label, hint) => ({ key, label, hint, type: 'bool' });
  const text = (key, label, hint, secret) => ({ key, label, hint, type: secret ? 'password' : 'text' });
  const sel = (key, label, hint, options) => ({ key, label, hint, type: 'select', options });
  const list = (key, label, hint) => ({ key, label, hint, type: 'list' });

  const SCHEMA = [
    { title: '서버 · 접속', fields: [
      text('bind-address', '바인드 주소', '예: 0.0.0.0:25565'),
      bool('enforce-secure-profile', '보안 프로필 강제', '서명된 채팅 요구'),
      text('server-icon', '서버 아이콘 파일', '64x64 PNG 경로'),
      bool('gpu-accel', 'GPU 가속', '가능하면 GPU 사용'),
      num('backup-keep', '백업 보관 개수', '오래된 백업은 삭제', 1, 1000),
      sel('forwarding', '프록시 포워딩', '프록시 뒤에서 실행할 때', ['none', 'bungee', 'velocity']),
      text('forwarding-secret', '포워딩 시크릿', 'velocity 사용 시 프록시와 일치', true),
    ] },
    { title: '네트워크 상세', fields: [
      num('network.send-queue-bytes', '연결당 송신 큐 (B)', '초과 시 느린 클라이언트 처리', 65536, 1073741824),
      num('network.connection-burst', '접속 버스트', '한 IP의 순간 허용 접속 수', 0, 10000),
      num('network.connection-per-second', '초당 접속 허용', '한 IP의 지속 접속 속도', 0, 10000),
    ] },
    { title: '월드젠', fields: [
      text('worldgen.seed', '월드 시드', '숫자 또는 문자열 (새 월드에만 적용)'),
    ] },
    { title: '속도 제한', fields: [
      bool('rate-limits.enabled', '속도 제한 사용', '끄면 채팅·명령어 제한 없음'),
      num('rate-limits.chat-burst', '채팅 버스트', '0 = 제한 없음', 0, 1000),
      num('rate-limits.chat-per-second', '채팅 초당', '', 0, 1000, 0.1),
      num('rate-limits.command-burst', '명령어 버스트', '0 = 제한 없음', 0, 1000),
      num('rate-limits.command-per-second', '명령어 초당', '', 0, 1000, 0.1),
      sel('rate-limits.action', '초과 시 동작', 'kick 또는 drop', ['kick', 'drop']),
    ] },
    { title: '플러그인 호스트', fields: [
      bool('plugins.enabled', '플러그인 호스트 사용', '내장 JVM 시작 (jar 빌드 필요)'),
      bool('plugins.dynamic-plugins', '동적 플러그인', ''),
      bool('plugins.auto-convert-native', '네이티브 자동 변환', ''),
      text('plugins.dir', '플러그인 폴더', ''),
      text('plugins.data-dir', '플러그인 데이터 폴더', ''),
      num('plugins.heap-mb', 'JVM 힙 (MB)', '', 64, 262144),
      text('plugins.api-version', 'API 버전', ''),
      text('plugins.host-jar', '호스트 jar', ''),
      list('plugins.runtime-classpath', '런타임 클래스패스', '한 줄에 jar 하나'),
    ] },
    // Split from the host card so the very tall plugin section does not leave a 500 px hole
    // in the neighbouring column.
    { title: '플러그인 호스트 · 제한', fields: [
      text('plugins.api-impl-class', 'API 구현 클래스', '비우면 NoopHostApi'),
      num('plugins.start-timeout-ms', '시작 타임아웃 (ms)', '', 1000, 3600000),
      num('plugins.call-timeout-ms', '호출 타임아웃 (ms)', '', 100, 3600000),
    ] },
  ];

  const inputs = new Map();
  const get = (obj, path) => path.split('.').reduce((o, k) => (o == null ? undefined : o[k]), obj);

  function build() {
    const frag = document.createDocumentFragment();
    for (const group of SCHEMA) {
      const card = document.createElement('article');
      card.className = 'bento-card glass';
      const h = document.createElement('h3');
      h.textContent = group.title;
      const listEl = document.createElement('div');
      listEl.className = 'field-list';
      for (const f of group.fields) {
        const row = document.createElement('div');
        row.className = 'field-row';
        const lab = document.createElement('div');
        const l = document.createElement('label');
        l.textContent = f.label;
        const s = document.createElement('span');
        s.textContent = f.hint || f.key;
        s.title = f.key;
        lab.append(l, s);
        let input;
        if (f.type === 'bool') {
          const wrap = document.createElement('label');
          wrap.className = 'ios-switch';
          input = document.createElement('input');
          input.type = 'checkbox';
          const track = document.createElement('span');
          track.className = 'ios-track';
          wrap.append(input, track);
          row.append(lab, wrap);
        } else if (f.type === 'select') {
          input = document.createElement('select');
          input.className = 'field-input';
          for (const o of f.options) input.add(new Option(o, o));
          row.append(lab, input);
        } else if (f.type === 'list') {
          input = document.createElement('textarea');
          input.className = 'field-input wide';
          input.rows = 3;
          input.spellcheck = false;
          row.append(lab, input);
        } else if (f.type === 'number') {
          input = document.createElement('input');
          input.type = 'number';
          input.className = 'field-input num';
          if (f.min !== undefined) input.min = f.min;
          if (f.max !== undefined) input.max = f.max;
          input.step = f.step ?? 1;
          row.append(lab, input);
        } else {
          input = document.createElement('input');
          input.type = f.type;
          input.className = 'field-input wide';
          input.autocomplete = 'off';
          row.append(lab, input);
        }
        inputs.set(f.key, { f, input });
        listEl.append(row);
      }
      card.append(h, listEl);
      frag.append(card);
    }
    // The mount also holds the hand-written cards; put the generated ones first.
    mount.prepend(frag);
  }

  function fill(config) {
    for (const { f, input } of inputs.values()) {
      const v = get(config, f.key);
      if (v === undefined) continue;
      if (f.type === 'bool') input.checked = Boolean(v);
      else if (f.type === 'list') input.value = Array.isArray(v) ? v.join('\n') : '';
      else input.value = String(v);
    }
  }

  function collect() {
    const updates = {};
    for (const { f, input } of inputs.values()) {
      if (f.type === 'bool') updates[f.key] = input.checked;
      else if (f.type === 'list') updates[f.key] = input.value.split('\n').map((s) => s.trim()).filter(Boolean);
      else if (f.type === 'number') {
        if (input.value === '') continue;
        const n = Number(input.value);
        if (Number.isFinite(n)) updates[f.key] = n;
      } else updates[f.key] = input.value;
    }
    return updates;
  }

  build();
  const reload = () => invoke('read_config_values').then(fill).catch(() => {});
  reload();
  document.getElementById('reloadConfigButton')?.addEventListener('click', reload);
  // The main Save handler merges these into its single save_config_values call, so two
  // read-modify-write cycles never race over ferrite.toml.
  window.__ferriteFullConfigUpdates = collect;
})();
