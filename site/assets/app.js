(() => {
  const $ = (id) => document.getElementById(id);
  const body = $("rankingBody");
  const select = $("scenarioSelect");
  const meta = $("boardMeta");
  const status = $("boardStatus");
  const refresh = $("refreshBoard");
  let state = { records: [], scenarios: [], generatedAt: null };

  const t = (key, vars) => (window.FerriteI18n ? window.FerriteI18n.t(key, vars) : key);
  const locale = () => (window.FerriteI18n?.lang === "en" ? "en-US" : "ko-KR");

  const escapeHtml = (value) => String(value).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));

  function emptyRow(message) {
    return `<tr class="empty"><td colspan="7">${escapeHtml(message)}</td></tr>`;
  }

  function formatMs(value) {
    const n = Number(value);
    return Number.isFinite(n) ? `${n.toFixed(2)} ms` : "—";
  }

  function formatDate(value) {
    if (!value) return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "—";
    return date.toLocaleDateString(locale(), { month: "short", day: "numeric" });
  }

  function render() {
    if (!state.records.length) {
      body.innerHTML = emptyRow(t("bench.empty"));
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
        <td>v${escapeHtml(r.version || "—")}${r.integrity === "sha256" || r.integrity === "official" ? ` <span class="receipt" title="${escapeHtml(t("bench.receipt"))}">✓</span>` : ""}</td>
        <td>${formatDate(r.createdAt)}</td>
      </tr>
    `).join("");
    if (rows.length > shown.length) {
      status.textContent = t("bench.showing", { total: rows.length, shown: shown.length });
    }
  }

  function fillScenarios() {
    const current = select.value;
    const options = state.scenarios.map((s) =>
      `<option value="${escapeHtml(s.key)}">${escapeHtml(s.label)} · ${escapeHtml(t("bench.count", { count: s.count }))}</option>`
    ).join("");
    select.innerHTML = `<option value="">${escapeHtml(t("bench.allScenarios"))}</option>${options}`;
    if (state.scenarios.some((s) => s.key === current)) select.value = current;
  }

  async function load() {
    refresh.disabled = true;
    meta.textContent = t("bench.loading");
    body.innerHTML = emptyRow(t("bench.loading"));
    try {
      const response = await fetch("/api/benchmarks?limit=500", { cache: "no-store" });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      state = await response.json();
      fillScenarios();
      render();
      const official = state.records.filter((r) => r.official).length;
      const submitted = state.records.length - official;
      meta.textContent = t("bench.meta", {
        total: state.records.length,
        submitted,
        official,
      });
      status.textContent = t("bench.officialBase");
    } catch (error) {
      body.innerHTML = emptyRow(t("bench.error"));
      meta.textContent = t("bench.connectionFailed");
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
        button.textContent = t("bench.copied");
        setTimeout(() => { button.textContent = t("bench.copy"); }, 1200);
      } catch {
        button.textContent = t("bench.copyFailed");
      }
    });
  });

  document.addEventListener("ferrite:langchange", () => {
    fillScenarios();
    render();
    load();
  });

  load();
})();
