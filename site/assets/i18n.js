(() => {
  const EN = {
    "meta.title": "Ferrite — a Minecraft 26.3 server rewritten in Rust",
    "meta.description": "Ferrite is a Folia-style regionized multithreaded Minecraft Java 26.3 (protocol 777) server written in Rust. 19.72 ms at 800 bots view 10, worldgen 133.4 chunks/s, pure-Rust worldgen.",
    "meta.ogTitle": "Ferrite — a Rust Minecraft 26.3 server",
    "meta.ogDescription": "Folia-style region multithreading, pure-Rust worldgen and .fworld v4 zstd storage. Measured v1.2.4 benchmarks.",
    "skip": "Skip to content",
    "brand.home": "Ferrite home",
    "lang.aria": "Language",
    "stats.aria": "Key metrics",
    "nav.aria": "Main sections",
    "nav.features": "Features",
    "nav.performance": "Performance",
    "nav.benchmarks": "Benchmarks",
    "nav.start": "Get started",
    "nav.download": "Download",
    "hero.title": "Rewritten in Rust<br><em>Minecraft server</em>",
    "hero.lede": "A <strong>Folia-style</strong> server that splits the world into independent regions and ticks them in parallel. Vanilla 26.3 data is the specification, and the protocol, worldgen and storage all run in one static binary.",
    "hero.download": "Get v1.2.4",
    "hero.bench": "Benchmark records",
    "hero.note": "GPL-3.0-or-later · Windows desktop app · Linux headless · 28 crates",
    "hero.finished": "800/800 finished",
    "stats.800.label": "800 bots · view 10",
    "stats.800.sub": "Avg MSPT · p99 36.25 ms",
    "stats.1000.label": "1,000 bots · view 2",
    "stats.1000.sub": "p99 MSPT · 1,000/1,000 finished",
    "stats.fanout.label": "Chunk fan-out",
    "stats.fanout.sub": "69.34 ms → 0.36 ms (SharedFrame)",
    "stats.worldgen.label": "Worldgen · 12 threads",
    "stats.worldgen.sub": "Overworld · pure Rust",
    "features.title": "A server redesigned.<br>Vanilla intact.",
    "features.lede": "Region ownership instead of a global tick lock. 26.3 data reports instead of guesswork. We changed the structure without cutting features.",
    "feature.regions.title": "Folia-style region multithreading",
    "feature.regions.body": "Active chunks belong to independent regions that own their entities, fluids, redstone and block updates. Cross-region movement uses a handoff protocol; there is no global tick lock.",
    "feature.vanilla.title": "Vanilla 26.3 as the spec",
    "feature.vanilla.body": "Terrain, biomes, 52 structures, loot tables, recipes, item components and block rules come directly from the official 26.3 data reports. We compare them block-by-block against a seed-777 oracle.",
    "feature.rust.title": "Pure-Rust engine",
    "feature.rust.body": "The protocol-777 codec, AES/CFB8 encryption, SIMD worldgen, parallel lighting and zstd storage all run natively inside one static binary.",
    "feature.storage.title": ".fworld v4 storage",
    "feature.storage.body": "Anvil is not the on-disk format. Incremental zstd chunks, 0.15 ms cold load, 45.68 ms full save. Existing worlds convert both ways with <code>ferrite-convert</code>.",
    "feature.plugins.title": "Dual plugin paths",
    "feature.plugins.body": "Run Paper/Spigot/Folia <code>.jar</code> plugins through an embedded JVM host, or transpile compatible plugins into dependency-free Rust C-ABI v2 <code>cdylib</code>s with hot reload. 100% coverage of 10 core Bukkit/Paper API classes without NMS.",
    "feature.desktop.title": "Desktop operations console",
    "feature.desktop.body": "Plugin hot-swap and <code>config.yml</code> editing, live player health and inventory changes, origin-based world pre-generation, <code>ferrite.toml</code> settings and server command buttons in one window.",
    "feature.bench.title": "Benchmarks ship with the product",
    "feature.bench.body": "The in-process server and protocol bots run from one binary. Pick individual cases in the desktop app, run them back-to-back, then upload results to compare against the leaderboard.",
    "perf.title": "v1.2.4 measured performance",
    "perf.lede": "Shared 12-vCPU Xeon 8358, <code>--release</code>, <code>lto = \"fat\"</code>. Absolute values move between sessions; raw logs and reruns are public.",
    "perf.caption": "Ferrite v1.2.4 average, p99 and peak RSS by bot load",
    "perf.th.scenario": "Scenario",
    "perf.th.avg": "Avg",
    "perf.th.p99": "p99",
    "perf.th.rss": "Peak RSS",
    "perf.foot": "30 s walk · server view 2 unless noted · client view 10",
    "perf.report": "Full report →",
    "perf.mini.stream.k": "800 bots · view 10",
    "perf.mini.stream.body": "Average 19.72 ms, p99 36.25 ms. Two samples span 19.72–20.65 ms, -37% against v1.2.3's 31.38 ms.",
    "perf.mini.worldgen.k": "Worldgen · 12 threads",
    "perf.mini.worldgen.body": "Overworld at 12 threads: 133.4 ch/s, +27% over v1.2.3's 104.7; one thread is 26.1 ch/s. The 1,000 ch/s goal was not reached.",
    "perf.mini.storage.k": "Storage",
    "perf.mini.storage.body": ".fworld v4 zstd full save is 45.68 ms for 64 chunks; incremental 1.78 ms, cold load 0.15 ms.",
    "perf.mini.slp.k": "Status listener",
    "perf.mini.slp.body": "Pipelined SLP is 12,218.7 req/s; sequential is 8,881.5 req/s.",
    "perf.mini.pregen.k": "Pregen · 512 chunks",
    "perf.mini.pregen.body": "Direct-save path is 1.86× faster. 1,024 chunks is 106.7 (1.49×), 2,048 is 113.8 (1.41×).",
    "perf.chart.latency": "All 13 scenarios: average and p99 tick time, v1.2.3 (gray) vs v1.2.4 (blue), with the percent change.",
    "perf.chart.trend": "Tick time across thirteen releases on the same shared host, one panel per scenario. The last point is this rerun.",
    "perf.chart.stages": "800 bots/view 10 tick time broken down per region tick. Gray is v1.2.3, blue is v1.2.4.",
    "perf.chart.worldgen": "Worldgen thread scaling (1–12 threads) and 12-thread throughput by dimension. Seed 12345, terrain, structures and decoration.",
    "perf.chart.micro": "64-chunk storage modes, SLP, pre-generation and 200-player chunk fan-out microbenchmarks (carried from 1.2.2, not re-measured in 1.2.4).",
    "perf.compare.title": "Compared with other servers",
    "perf.compare.server": "Server",
    "perf.compare.join": "100-bot join p50",
    "perf.compare.rss": "100-bot peak RSS",
    "perf.compare.note": "At 100 bots in the same external harness, Ferrite joins 13.2× faster than Paper and 75.2× faster than Folia, with 18.1× / 17.7× less memory. The Ferrite 1.2.4 row is from the repository's own harness, so it is shown for reference and not used in these ratios; the other servers are the 2026-12-01 external-harness snapshot, not a same-run A/B.",
    "perf.fineprint": "The v1.2.4 13-scenario matrix ran on 2026-12-11 on the shared host (load 4.4–9.9). 800/view 10 is the best of two samples at 19.72 / 36.25 ms (v1.2.3: 31.38 / 57.20); 12 of 13 averages improved and every p99 is lower, the exception being the 400 superflat average (+9%, within noise). Worldgen reached 133.4 ch/s at 12 threads with an unchanged terrain hash; the 1,000 ch/s goal was not reached. Storage, SLP and pregen figures are carried from 1.2.2. Most rows are single runs, not a matched-load A/B; raw logs and per-scenario p99.9, peak RSS and CPU are published.",
    "bench.title": "Where does my machine rank?",
    "bench.lede": "Upload a run from the desktop app and it is ranked against the official baseline for the same scenario. Lowest average MSPT wins.",
    "bench.boardTitle": "Ferrite Bench leaderboard",
    "bench.filter": "Scenario",
    "bench.refresh": "Refresh",
    "bench.th.rank": "Rank",
    "bench.th.scenario": "Scenario",
    "bench.th.avg": "Avg",
    "bench.th.p99": "p99",
    "bench.th.machine": "Machine",
    "bench.th.version": "Version",
    "bench.th.date": "Date",
    "bench.status": "Official v1.2.4 results are included as the baseline. A ✓ marks a SHA-256 receipt or the official baseline.",
    "bench.receipt": "SHA-256 receipt verified by the hub",
    "bench.upload": "Upload from the app →",
    "bench.loading": "Loading records…",
    "bench.empty": "No records yet. Upload the first Ferrite Bench result.",
    "bench.error": "Could not reach the ranking server. Try again shortly.",
    "bench.connectionFailed": "Connection failed",
    "bench.meta": "{total} records · {submitted} submitted · {official} official",
    "bench.showing": "Showing the top {shown} of {total}.",
    "bench.allScenarios": "All scenarios",
    "bench.count": "{count}",
    "bench.officialBase": "Official results are the v1.2.4 baseline measured on a shared 12-vCPU host. Lowest average MSPT wins.",
    "bench.copy": "Copy",
    "bench.copied": "Copied",
    "bench.copyFailed": "Copy failed",
    "start.title": "Open a server in 3 minutes",
    "start.lede": "Release packages bundle the server, benchmark harness, converters and extractor. Mojang data is extracted locally on first run.",
    "start.step1.title": "Download the release",
    "start.step1.body": "Unpack the Windows <code>.zip</code> or Linux <code>.tar.gz</code>. The Windows desktop app needs WebView2.",
    "start.step2.title": "Accept the EULA and run",
    "start.step2.body": "Set <code>eula=true</code> in <code>eula.txt</code>, then start the server. With Java 25 installed, vanilla data is extracted automatically.",
    "start.step3.title": "Verify with a benchmark",
    "start.step3.body": "Run <code>ferrite-bench</code> from the same folder. The desktop app adds individual cases and world presets.",
    "start.copy": "Copy",
    "start.code.bench": "# Benchmark (in-process server + bots)",
    "start.code.convert": "# World conversion",
    "start.codeNote": "Without a Java 25 JDK, run <code>ferrite-fetch</code> first. Vanilla data is never committed to the repository.",
    "cta.title": "We kept vanilla.<br>We dropped the tick lock.",
    "cta.github": "View on GitHub",
    "cta.docs": "Read the docs",
    "footer.fine": "Unofficial project, not affiliated with or endorsed by Mojang or Microsoft."
  };

  const KO = {
    "bench.loading": "기록을 불러오는 중…",
    "bench.empty": "아직 기록이 없습니다. 첫 번째 Ferrite Bench 기록을 올려보세요.",
    "bench.error": "랭킹 서버에 연결할 수 없습니다. 잠시 후 다시 시도하세요.",
    "bench.connectionFailed": "연결 실패",
    "bench.meta": "{total}개 기록 · 제출 {submitted} · 공식 {official}",
    "bench.showing": "{total}개 중 상위 {shown}개를 표시합니다.",
    "bench.allScenarios": "전체 시나리오",
    "bench.count": "{count}개",
    "bench.officialBase": "공식 기록은 공유 12-vCPU 호스트에서 측정된 v1.2.4 기준선입니다. 낮은 평균 MSPT가 1위입니다.",
    "perf.chart.latency": "13개 전체 시나리오의 평균·p99 틱 시간을 v1.2.3(회색)과 v1.2.4(파랑)로 비교하고 변화율을 표시했습니다.",
    "perf.chart.trend": "같은 공유 호스트에서 측정한 13개 릴리스의 틱 시간 추이(시나리오별 패널). 마지막 점이 이번 재측정입니다.",
    "perf.chart.stages": "800봇 view 10의 틱 시간을 리전 틱당 단계별로 분해했습니다. 회색이 1.2.3, 파랑이 1.2.4입니다.",
    "perf.chart.worldgen": "월드젠 스레드 스케일링(1–12스레드)과 12스레드 차원별 처리량. 시드 12345, 지형·구조물·데코레이션 포함.",
    "perf.chart.micro": "64청크 저장 모드, SLP, 프리젠, 200인 청크 팬아웃 마이크로벤치마크(1.2.2 측정 이월, 1.2.4에서 재측정하지 않음).",
    "perf.compare.title": "다른 서버와 비교",
    "perf.compare.server": "서버",
    "perf.compare.join": "100봇 접속 p50",
    "perf.compare.rss": "100봇 피크 RSS",
    "perf.compare.note": "같은 외부 하니스의 100봇 기준으로 Ferrite는 Paper보다 13.2×, Folia보다 75.2× 빠르게 접속하고, 메모리는 18.1× / 17.7× 적게 씁니다. Ferrite 1.2.4 행은 저장소 자체 하니스 측정이라 참고용으로만 보이고 이 배수 계산에는 쓰지 않았으며, 나머지 서버는 2026-12-01 외부 하니스 스냅샷으로 같은 실행의 A/B가 아닙니다.",
    "perf.mini.pregen.k": "프리젠 · 512청크",
    "perf.mini.pregen.body": "직접 저장 경로 1.86×. 1,024청크는 106.7(1.49×), 2,048청크는 113.8(1.41×)입니다.",
    "bench.copy": "복사",
    "bench.copied": "복사됨",
    "bench.copyFailed": "복사 실패",
    "lang.aria": "언어",
    "stats.aria": "주요 수치"
  };

  const meta = {
    title: document.title,
    description: document.querySelector('meta[name="description"]'),
    ogTitle: document.querySelector('meta[property="og:title"]'),
    ogDescription: document.querySelector('meta[property="og:description"]'),
  };
  const originalMeta = {
    description: meta.description?.content || "",
    ogTitle: meta.ogTitle?.content || "",
    ogDescription: meta.ogDescription?.content || "",
  };

  let current = "ko";
  const storageKey = "ferrite-lang";
  const params = new URLSearchParams(location.search);
  const stored = (() => {
    try { return localStorage.getItem(storageKey); } catch { return null; }
  })();
  const browser = (navigator.language || "").toLowerCase();
  const initial = params.get("lang") === "en" || params.get("lang") === "ko"
    ? params.get("lang")
    : stored === "en" || stored === "ko"
      ? stored
      : browser.startsWith("ko") ? "ko" : "en";

  function t(key, vars = {}) {
    const dictionary = current === "en" ? EN : KO;
    let text = dictionary[key] ?? EN[key] ?? key;
    for (const [name, value] of Object.entries(vars)) {
      text = text.split(`{${name}}`).join(String(value));
    }
    return text;
  }

  function apply(lang) {
    current = lang;
    document.documentElement.lang = lang;
    const titleElement = document.querySelector("title");
    if (titleElement && titleElement.dataset.koText === undefined) {
      titleElement.dataset.koText = meta.title;
    }
    document.title = lang === "en" ? EN["meta.title"] : meta.title;
    if (meta.description) {
      meta.description.content = lang === "en" ? EN["meta.description"] : originalMeta.description;
    }
    if (meta.ogTitle) {
      meta.ogTitle.content = lang === "en" ? EN["meta.ogTitle"] : originalMeta.ogTitle;
    }
    if (meta.ogDescription) {
      meta.ogDescription.content = lang === "en" ? EN["meta.ogDescription"] : originalMeta.ogDescription;
    }

    document.querySelectorAll("[data-i18n]").forEach((element) => {
      if (element.dataset.koText === undefined) element.dataset.koText = element.textContent;
      const value = lang === "en" ? EN[element.dataset.i18n] : element.dataset.koText;
      if (value !== undefined) element.textContent = value;
    });
    document.querySelectorAll("[data-i18n-html]").forEach((element) => {
      if (element.dataset.koHtml === undefined) element.dataset.koHtml = element.innerHTML;
      const value = lang === "en" ? EN[element.dataset.i18nHtml] : element.dataset.koHtml;
      if (value !== undefined) element.innerHTML = value;
    });
    document.querySelectorAll("[data-i18n-aria]").forEach((element) => {
      if (element.dataset.koAria === undefined) element.dataset.koAria = element.getAttribute("aria-label") || "";
      const value = lang === "en" ? EN[element.dataset.i18nAria] : element.dataset.koAria;
      if (value !== undefined) element.setAttribute("aria-label", value);
    });
    document.querySelectorAll("[data-lang]").forEach((button) => {
      const active = button.dataset.lang === lang;
      button.classList.toggle("active", active);
      button.setAttribute("aria-pressed", String(active));
    });
    document.dispatchEvent(new CustomEvent("ferrite:langchange", { detail: { lang } }));
  }

  function setLang(lang) {
    if (lang !== "ko" && lang !== "en") return;
    apply(lang);
    try { localStorage.setItem(storageKey, lang); } catch {}
    const url = new URL(location.href);
    url.searchParams.set("lang", lang);
    history.replaceState(null, "", url.href);
  }

  document.querySelectorAll("[data-lang]").forEach((button) => {
    button.addEventListener("click", () => setLang(button.dataset.lang));
  });

  window.FerriteI18n = {
    get lang() { return current; },
    setLang,
    t,
    apply,
  };

  apply(initial);
})();
