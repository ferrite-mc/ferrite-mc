// Plugin manager, world pregeneration and live player panels.
// Loaded after dashboard.js; all server actions go through the existing Tauri commands.
(() => {
  const $ = (s) => document.querySelector(s);
  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke ?? (async () => null);
  const listen = tauri?.event?.listen ?? (async () => () => {});

  const esc = (value) => String(value ?? '').replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));

  function toast(message) {
    const node = $('#toast');
    if (!node) return;
    node.textContent = message;
    node.classList.add('show');
    clearTimeout(toast.timer);
    toast.timer = setTimeout(() => node.classList.remove('show'), 3200);
  }

  const phase = () => document.body.dataset.phase || 'stopped';

  async function command(line) {
    if (phase() !== 'running') {
      toast('서버가 실행 중일 때만 명령을 보낼 수 있습니다.');
      return false;
    }
    try {
      await invoke('send_command', { command: line });
      return true;
    } catch (error) {
      toast(typeof error === 'string' ? error : error?.message ?? String(error));
      return false;
    }
  }

  function fmtDuration(sec) {
    const total = Math.max(0, Math.floor(Number(sec) || 0));
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    return h ? `${h}h ${m}m` : m ? `${m}m ${s}s` : `${s}s`;
  }

  // ---- Plugins -------------------------------------------------------------------------
  let pluginState = { plugins: [], hostRunning: false, enabled: false };
  let configPlugin = null;

  const statusLabel = {
    running: '실행 중', ready: '대기 중', disabled: '비활성', failed: '실패', native: 'Rust 네이티브',
  };

  function renderPlugins() {
    const grid = $('#pluginGrid');
    if (!grid) return;
    const summary = $('#pluginSummary');
    if (summary) {
      summary.textContent = `플러그인 폴더 ${pluginState.dir || '—'} · JVM ${pluginState.hostRunning ? '실행 중' : pluginState.enabled ? '시작 대기' : '꺼짐'} · ${pluginState.plugins.length}개`;
    }
    if (!pluginState.plugins.length) {
      grid.innerHTML = `<div class="plugin-empty glass"><strong>플러그인이 없습니다</strong><span>plugins/ 폴더에 .jar를 넣거나 Rust 네이티브 .dll을 추가하세요.</span></div>`;
      return;
    }
    grid.innerHTML = pluginState.plugins.map((plugin) => {
      const running = plugin.status === 'running' || plugin.status === 'native';
      const disabled = !plugin.enabled || plugin.status === 'disabled';
      const conversion = plugin.conversion;
      const conversionText = conversion
        ? `<span class="plugin-convert ${esc(conversion.state)}" title="${esc(conversion.detail)}">${esc(conversion.state === 'built' ? 'Rust 변환 완료' : conversion.state === 'failed' ? '변환 실패' : conversion.state === 'fallback' ? 'JVM 유지' : '변환 중…')}</span>`
        : '';
      return `<article class="plugin-card glass" data-file="${esc(plugin.file)}">
        <div class="plugin-card-head">
          <span class="plugin-avatar" style="--hue:${Number(plugin.hue) || 210}">${plugin.image ? `<img src="${esc(plugin.image)}" alt="">` : esc(plugin.icon)}</span>
          <div class="plugin-title">
            <strong>${esc(plugin.name)}</strong>
            <span>${esc(plugin.version || '—')}${plugin.authors ? ` · ${esc(plugin.authors)}` : ''}</span>
          </div>
          <span class="plugin-runtime ${plugin.runtime}">${plugin.runtime === 'native' ? 'RUST' : 'JVM'}</span>
        </div>
        <p class="plugin-desc">${esc(plugin.description || '설명이 없는 플러그인입니다.')}</p>
        <div class="plugin-card-foot">
          <span class="plugin-state ${esc(plugin.status)}" title="${esc(plugin.error || '')}">${running ? '●' : '○'} ${statusLabel[plugin.status] || plugin.status}</span>
          ${conversionText}
          <span class="spacer"></span>
          <button class="ghost-pill tiny" type="button" data-config="${esc(plugin.name)}">설정</button>
          ${plugin.runtime === 'jvm' ? `<button class="ghost-pill tiny" type="button" data-convert="${esc(plugin.file)}" ${conversion && ['queued', 'running'].includes(conversion.state) ? 'disabled' : ''}>Rust 변환</button>` : ''}
          ${plugin.runtime === 'jvm' ? `<label class="ios-switch plugin-switch" title="${disabled ? '활성화' : '비활성화'}">
            <input type="checkbox" data-toggle="${esc(plugin.file)}" ${plugin.enabled && !disabled ? 'checked' : ''}>
            <span class="ios-track"></span>
          </label>` : ''}
        </div>
      </article>`;
    }).join('');
  }

  async function refreshPlugins() {
    try {
      pluginState = await invoke('plugins_snapshot') || pluginState;
      renderPlugins();
    } catch (error) {
      toast(typeof error === 'string' ? error : error?.message ?? String(error));
    }
  }

  async function openPluginConfig(name) {
    try {
      const file = await invoke('plugin_config_read', { name });
      configPlugin = name;
      $('#pluginEditor').hidden = false;
      $('#pluginEditorTitle').textContent = `${name} · 설정`;
      $('#pluginEditorPath').textContent = file?.path || '';
      $('#pluginConfigText').value = file?.text || '';
      $('#pluginEditor').scrollIntoView({ behavior: 'smooth', block: 'nearest' });
    } catch (error) {
      toast(typeof error === 'string' ? error : error?.message ?? String(error));
    }
  }

  function bindPlugins() {
    $('#pluginRefreshButton')?.addEventListener('click', refreshPlugins);
    $('#pluginGrid')?.addEventListener('click', async (event) => {
      const config = event.target.closest('[data-config]');
      if (config) { openPluginConfig(config.dataset.config); return; }
      const convert = event.target.closest('[data-convert]');
      if (convert) {
        try {
          await invoke('plugin_convert', { file: convert.dataset.convert });
          toast('Rust 변환을 시작했습니다. 완료되면 카드에 표시됩니다.');
          setTimeout(refreshPlugins, 900);
        } catch (error) {
          toast(typeof error === 'string' ? error : error?.message ?? String(error));
        }
      }
    });
    $('#pluginGrid')?.addEventListener('change', async (event) => {
      const input = event.target.closest('[data-toggle]');
      if (!input) return;
      try {
        const message = await invoke('set_plugin_enabled', { file: input.dataset.toggle, enabled: input.checked });
        toast(message || '플러그인 상태를 변경했습니다.');
        refreshPlugins();
      } catch (error) {
        input.checked = !input.checked;
        toast(typeof error === 'string' ? error : error?.message ?? String(error));
      }
    });
    $('#pluginEditorClose')?.addEventListener('click', () => { $('#pluginEditor').hidden = true; });
    $('#pluginConfigSave')?.addEventListener('click', async () => {
      if (!configPlugin) return;
      try {
        const path = await invoke('plugin_config_write', { name: configPlugin, text: $('#pluginConfigText').value });
        toast(`플러그인 설정 저장 완료: ${path}`);
      } catch (error) {
        toast(typeof error === 'string' ? error : error?.message ?? String(error));
      }
    });
    $('#pluginConvertAllButton')?.addEventListener('click', async () => {
      const jars = pluginState.plugins.filter((plugin) => plugin.runtime === 'jvm' && plugin.enabled && plugin.status !== 'disabled');
      if (!jars.length) { toast('변환할 JVM 플러그인이 없습니다.'); return; }
      for (const plugin of jars) {
        try { await invoke('plugin_convert', { file: plugin.file }); } catch (_) {}
      }
      toast(`${jars.length}개 JVM 플러그인의 Rust 변환을 시작했습니다.`);
      setTimeout(refreshPlugins, 1200);
    });
  }

  // ---- Pregeneration -------------------------------------------------------------------
  function renderPregen(progress) {
    const running = Boolean(progress?.running);
    const percent = Math.max(0, Math.min(100, Number(progress?.percent) || 0));
    const done = Number(progress?.done) || 0;
    const total = Number(progress?.total) || 0;
    if ($('#pregenPercent')) $('#pregenPercent').textContent = total ? `${percent.toFixed(1)}%` : '대기 중';
    if ($('#pregenFill')) $('#pregenFill').style.width = `${percent}%`;
    if ($('#pregenDone')) $('#pregenDone').textContent = total ? `${done.toLocaleString()} / ${total.toLocaleString()}` : '—';
    if ($('#pregenRate')) $('#pregenRate').textContent = progress?.chunksPerSec ? `${Number(progress.chunksPerSec).toFixed(1)} 청크/s` : '—';
    if ($('#pregenElapsed')) $('#pregenElapsed').textContent = progress?.elapsedSecs ? fmtDuration(progress.elapsedSecs) : '—';
    if ($('#pregenEta')) $('#pregenEta').textContent = running && progress?.etaSecs ? fmtDuration(progress.etaSecs) : running ? '계산 중' : '—';
    if ($('#pregenHint')) {
      $('#pregenHint').textContent = phase() === 'running'
        ? (running ? `생성 중 · ${progress?.dimension || ''} (${progress?.width || 0}청크 폭)` : '서버 준비 완료. 범위를 지정해 시작하세요.')
        : '서버 실행 중에만 시작할 수 있습니다.';
    }
    const button = $('#pregenStartButton');
    if (button) button.disabled = phase() !== 'running' || running;
  }

  function bindWorld() {
    $('#pregenStartButton')?.addEventListener('click', async () => {
      const x = Math.trunc(Number($('#pregenXInput')?.value) || 0);
      const z = Math.trunc(Number($('#pregenZInput')?.value) || 0);
      const count = Math.max(1, Math.min(65536, Math.trunc(Number($('#pregenCountInput')?.value) || 1024)));
      const dimension = $('#pregenDimensionSelect')?.value || 'overworld';
      if (await command(`pregen from ${x} ${z} ${count} ${dimension}`)) {
        toast(`프리젠 시작: (${x}, ${z})에서 ${count.toLocaleString()}청크`);
      }
    });
    setInterval(() => renderPregen(lastDashboard?.pregen), 1000);
  }

  // ---- Players -------------------------------------------------------------------------
  let players = [];
  let selected = null;
  let selectedSlot = null;
  let activeView = null;

  const slotName = (slot) => {
    if (slot <= 8) return `hotbar.${slot}`;
    if (slot <= 35) return `inventory.${slot - 9}`;
    return ['armor.feet', 'armor.legs', 'armor.chest', 'armor.head', 'weapon.offhand'][slot - 36] || `container.${slot}`;
  };
  const slotLabel = (slot) => {
    if (slot <= 8) return `핫바 ${slot + 1}`;
    if (slot <= 35) return `인벤 ${slot - 8}`;
    return ['부츠', '레깅스', '흉갑', '헬멧', '왼손'][slot - 36] || `슬롯 ${slot}`;
  };

  function renderPlayerList() {
    const list = $('#playerList');
    const badge = $('#playerCountBadge');
    if (badge) badge.textContent = `${players.length}명 온라인`;
    if (!list) return;
    if (!players.length) {
      list.innerHTML = `<div class="stage-empty">서버에 접속한 플레이어가 없습니다.</div>`;
      $('#playerDetail').innerHTML = `<div class="stage-empty">왼쪽에서 플레이어를 선택하세요.</div>`;
      return;
    }
    if (!selected || !players.some((player) => player.name === selected)) {
      selected = players[0].name;
      selectedSlot = null;
    }
    list.innerHTML = players.map((player) => {
      const health = Math.max(0, Math.min(20, Number(player.health) || 0));
      return `<button type="button" class="player-row ${player.name === selected ? 'active' : ''}" data-player="${esc(player.name)}">
        <span class="player-avatar">${esc(player.name.slice(0, 1).toUpperCase())}</span>
        <span class="player-row-main"><strong>${esc(player.name)}</strong><span>${esc(player.dimension)} · ${player.gamemode === 1 ? 'Creative' : player.gamemode === 3 ? 'Spectator' : player.gamemode === 0 ? 'Survival' : 'Adventure'}</span></span>
        <span class="player-health-mini"><i style="width:${(health / 20) * 100}%"></i></span>
      </button>`;
    }).join('');
  }

  function renderPlayerDetail() {
    const detail = $('#playerDetail');
    const player = players.find((entry) => entry.name === selected);
    if (!detail) return;
    if (!player) {
      detail.innerHTML = `<div class="stage-empty">왼쪽에서 플레이어를 선택하세요.</div>`;
      return;
    }
    // The panel refreshes twice a second. Replacing the DOM while the operator is editing
    // an inventory slot would erase the caret and the typed item, so leave it alone until
    // the field loses focus (the next event repaints it).
    if (detail.contains(document.activeElement)) return;
    const health = Math.max(0, Number(player.health) || 0);
    const maxHealth = Math.max(1, Number(player.maxHealth) || 20);
    const food = Math.max(0, Math.min(20, Number(player.food) || 0));
    const items = Array.isArray(player.inventory) ? player.inventory : [];
    const grid = Array.from({ length: 41 }, (_, slot) => {
      const item = items.find((entry) => entry.slot === slot);
      return `<button type="button" class="inv-slot ${item ? 'filled' : ''}" data-slot="${slot}" title="${esc(slotLabel(slot))}${item ? ` · ${esc(item.item)} x${item.count}` : ''}">
        <span class="inv-index">${slotLabel(slot)}</span>
        ${item ? `<span class="inv-item">${esc(item.item.replace('minecraft:', ''))}</span><b>${item.count}</b>` : ''}
      </button>`;
    }).join('');
    detail.innerHTML = `<div class="player-detail-head">
        <span class="player-avatar large">${esc(player.name.slice(0, 1).toUpperCase())}</span>
        <div><h3>${esc(player.name)}</h3><p>${esc(player.dimension)} · ${player.pos.map((n) => Number(n).toFixed(1)).join(', ')}</p></div>
        <span class="spacer"></span><span class="lock-badge">${player.xpLevel ?? 0} LV</span>
      </div>
      <div class="player-bars">
        <div class="player-bar"><span>체력 ${health.toFixed(1)} / ${maxHealth.toFixed(0)}</span><div><i class="health" style="width:${Math.min(100, (health / maxHealth) * 100)}%"></i></div></div>
        <div class="player-bar"><span>배고픔 ${food} / 20</span><div><i class="food" style="width:${(food / 20) * 100}%"></i></div></div>
      </div>
      <div class="player-controls">
        <label>체력 <input id="playerHealthInput" class="field-input num" type="number" min="0" max="1024" step="0.5" value="${health.toFixed(1)}"></label>
        <label>배고픔 <input id="playerFoodInput" class="field-input num" type="number" min="0" max="20" value="${food}"></label>
        <label>레벨 <input id="playerXpInput" class="field-input num" type="number" min="0" max="10000" value="${player.xpLevel ?? 0}"></label>
        <label>게임모드 <select id="playerGamemodeSelect" class="field-input"><option value="survival" ${player.gamemode === 0 ? 'selected' : ''}>Survival</option><option value="creative" ${player.gamemode === 1 ? 'selected' : ''}>Creative</option><option value="adventure" ${player.gamemode === 2 ? 'selected' : ''}>Adventure</option><option value="spectator" ${player.gamemode === 3 ? 'selected' : ''}>Spectator</option></select></label>
        <button class="send-pill" type="button" id="playerApplyButton">적용</button>
      </div>
      <div class="player-quick">
        <button class="ghost-pill tiny" type="button" data-pcmd="effect give ${esc(player.name)} minecraft:instant_health 1 5 true">회복</button>
        <button class="ghost-pill tiny" type="button" data-pcmd="clear ${esc(player.name)}">인벤 비우기</button>
        <button class="ghost-pill tiny" type="button" data-pcmd="gamemode spectator ${esc(player.name)}">관전</button>
        <button class="ghost-pill tiny" type="button" data-pcmd="tp ${esc(player.name)} 0 100 0">스폰으로</button>
      </div>
      <h4 class="inv-title">인벤토리 <span>슬롯을 누르면 아래 편집기에 들어갑니다</span></h4>
      <div class="inv-grid">${grid}</div>
      <div class="inv-editor">
        <span class="lock-badge" id="invSlotLabel">슬롯 선택</span>
        <input id="invItemInput" class="field-input" type="text" placeholder="minecraft:diamond_sword" spellcheck="false">
        <input id="invCountInput" class="field-input num" type="number" min="0" max="64" value="1">
        <button id="invApplyButton" class="send-pill" type="button">슬롯 변경</button>
      </div>`;
    detail.querySelectorAll('[data-pcmd]').forEach((button) => {
      button.addEventListener('click', () => command(button.dataset.pcmd));
    });
    if (selectedSlot != null) {
      $('#invSlotLabel').textContent = `${slotLabel(selectedSlot)} (${slotName(selectedSlot)})`;
      const item = items.find((entry) => entry.slot === selectedSlot);
      $('#invItemInput').value = item?.item || '';
      $('#invCountInput').value = String(item?.count || 1);
    }
    detail.querySelectorAll('[data-slot]').forEach((button) => {
      button.addEventListener('click', () => {
        selectedSlot = Number(button.dataset.slot);
        $('#invSlotLabel').textContent = `${slotLabel(selectedSlot)} (${slotName(selectedSlot)})`;
        const item = items.find((entry) => entry.slot === selectedSlot);
        $('#invItemInput').value = item?.item || '';
        $('#invCountInput').value = String(item?.count || 1);
      });
    });
    $('#playerApplyButton')?.addEventListener('click', async () => {
      const h = Math.max(0, Math.min(maxHealth, Number($('#playerHealthInput').value) || 0));
      const f = Math.max(0, Math.min(20, Math.trunc(Number($('#playerFoodInput').value) || 0)));
      const level = Math.max(0, Math.trunc(Number($('#playerXpInput').value) || 0));
      const mode = $('#playerGamemodeSelect').value;
      await command(`data merge entity ${player.name} {Health:${h}f,foodLevel:${f}}`);
      await command(`gamemode ${mode} ${player.name}`);
      await command(`xp set ${player.name} ${level} levels`);
    });
    $('#invApplyButton')?.addEventListener('click', async () => {
      if (selectedSlot == null) { toast('먼저 인벤토리 슬롯을 선택하세요.'); return; }
      const item = $('#invItemInput').value.trim() || 'minecraft:air';
      const count = Math.max(0, Math.min(64, Math.trunc(Number($('#invCountInput').value) || 0)));
      await command(`item replace entity ${player.name} ${slotName(selectedSlot)} with ${item} ${count}`);
    });
  }

  function renderPlayers() {
    renderPlayerList();
    renderPlayerDetail();
  }

  function bindPlayers() {
    $('#playerList')?.addEventListener('click', (event) => {
      const row = event.target.closest('[data-player]');
      if (!row) return;
      if (selected !== row.dataset.player) selectedSlot = null;
      selected = row.dataset.player;
      renderPlayers();
    });
  }

  // ---- Dashboard bridge ----------------------------------------------------------------
  let lastDashboard = null;
  let lastPhase = null;
  function onDashboard(dashboard) {
    lastDashboard = dashboard;
    renderPregen(dashboard?.pregen);
    if (lastPhase !== phase()) {
      lastPhase = phase();
      renderPregen(dashboard?.pregen);
    }
  }

  function bindSettings() {
    $('#applyDifficultyButton')?.addEventListener('click', async () => {
      if (phase() !== 'running') { toast('서버 실행 중에만 즉시 적용할 수 있습니다.'); return; }
      const names = ['peaceful', 'easy', 'normal', 'hard'];
      const value = names[Math.max(0, Math.min(3, Number($('#difficultySelect')?.value) || 0))];
      await command(`difficulty ${value}`);
    });
    const applyButton = $('#applyDifficultyButton');
    setInterval(() => {
      if (applyButton) applyButton.disabled = phase() !== 'running';
      const pregen = $('#pregenStartButton');
      if (pregen) pregen.disabled = phase() !== 'running' || Boolean(lastDashboard?.pregen?.running);
    }, 1000);
  }

  function onView(view) {
    activeView = view;
    if (view === 'plugins') refreshPlugins();
    if (view === 'players') renderPlayers();
    if (view === 'world') renderPregen(lastDashboard?.pregen);
  }

  // Rust conversion runs in a background thread; keep its card state live while the tab is open.
  setInterval(() => {
    if (activeView === 'plugins' && document.visibilityState === 'visible') refreshPlugins();
  }, 1500);

  window.addEventListener('ferrite-view', (event) => onView(event.detail));
  listen('server-players', (event) => {
    players = Array.isArray(event.payload) ? event.payload : [];
    renderPlayers();
  }).catch(() => {});
  listen('server-dashboard', (event) => onDashboard(event.payload)).catch(() => {});
  listen('server-stopped', () => { players = []; renderPlayers(); renderPregen(null); }).catch(() => {});

  bindPlugins();
  bindWorld();
  bindPlayers();
  bindSettings();
  refreshPlugins();
  renderPlayers();
})();
