(() => {
  const $ = (id) => document.getElementById(id);
  const body = $("rankingBody");
  const select = $("scenarioSelect");
  const meta = $("boardMeta");
  const status = $("boardStatus");
  const refresh = $("refreshBoard");
  let state = { records: [], scenarios: [], generatedAt: null };

  const escapeHtml = (value) => String(value).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));

  function formatMs(value) {
    const n = Number(value);
    return Number.isFinite(n) ? `${n.toFixed(2)} ms` : "—";
  }

  function formatDate(value) {
    if (!value) return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "—";
    return date.toLocaleDateString("ko-KR", { month: "short", day: "numeric" });
  }

  function render() {
    if (!state.records.length) {
      body.innerHTML = `<tr class="empty"><td colspan="7">아직 기록이 없습니다. 첫 번째 Ferrite Bench 기록을 올려보세요.</td></tr>`;
      return;
    }
    const scenario = select.value;
    const rows = scenario ? state.records.filter((r) => r.scenario === scenario) : state.records;
    const shown = rows.slice(0, 60);
    body.innerHTML = shown.map((r) => `
      <tr class="${r.official ? "official" : ""}">
        <td><span class="rank">${r.rank}</span></td>
        <td>${escapeHtml(r.scenarioLabel)}</td>
        <td>${formatMs(r.avgMspt)}</td>
        <td>${formatMs(r.p99Mspt)}</td>
        <td>${escapeHtml(r.machine || "—")}</td>
        <td>v${escapeHtml(r.version || "—")}</td>
        <td>${formatDate(r.createdAt)}</td>
      </tr>
    `).join("");
    if (rows.length > shown.length) {
      status.textContent = `${rows.length}개 중 상위 ${shown.length}개를 표시합니다.`;
    }
  }

  function fillScenarios() {
    const current = select.value;
    const options = state.scenarios.map((s) =>
      `<option value="${escapeHtml(s.key)}">${escapeHtml(s.label)} · ${s.count}개</option>`
    ).join("");
    select.innerHTML = `<option value="">전체 시나리오</option>${options}`;
    if (state.scenarios.some((s) => s.key === current)) select.value = current;
  }

  async function load() {
    refresh.disabled = true;
    meta.textContent = "기록을 불러오는 중…";
    try {
      const response = await fetch("/api/benchmarks?limit=500", { cache: "no-store" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      state = await response.json();
      fillScenarios();
      render();
      const official = state.records.filter((r) => r.official).length;
      const submitted = state.records.length - official;
      meta.textContent = `${state.records.length}개 기록 · 제출 ${submitted} · 공식 ${official}`;
      status.textContent = "공식 기록은 공유 12-vCPU 호스트에서 측정된 v1.1.0 기준선입니다. 낮은 평균 MSPT가 1위입니다.";
    } catch (error) {
      body.innerHTML = `<tr class="empty"><td colspan="7">랭킹 서버에 연결할 수 없습니다. 잠시 후 다시 시도하세요.</td></tr>`;
      meta.textContent = "연결 실패";
      status.textContent = String(error);
    } finally {
      refresh.disabled = false;
    }
  }

  select.addEventListener("change", render);
  refresh.addEventListener("click", load);
  document.querySelectorAll("[data-copy]").forEach((button) => {
    button.addEventListener("click", async () => {
      const target = $(button.dataset.copy);
      if (!target) return;
      const text = target.innerText;
      try {
        await navigator.clipboard.writeText(text);
        const previous = button.textContent;
        button.textContent = "복사됨";
        setTimeout(() => { button.textContent = previous; }, 1200);
      } catch {
        button.textContent = "복사 실패";
      }
    });
  });

  load();
})();
