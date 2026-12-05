<div align="center">

# Ferrite `v0.5.0` (pre-release)

**Folia 스타일 리전 멀티스레딩 기반 순수 Rust Minecraft Java 26.3 서버**  
<sub>단일 틱 루프 병목을 없애고, 바닐라 26.3 코어·월드젠·라이팅·스토리지·플러그인 호스트를 네이티브 Rust 병렬 아키텍처로 구현했습니다.</sub>

<p>
  <img src="https://img.shields.io/badge/Release-v0.5.0%20pre--release-ef4444?style=flat-square" alt="Release v0.5.0 pre-release">
  <img src="https://img.shields.io/badge/Rust-Edition%202024-f97316?style=flat-square&logo=rust" alt="Rust Edition 2024">
  <img src="https://img.shields.io/badge/Minecraft-26.3%20(Protocol%20777)-22c55e?style=flat-square" alt="Minecraft 26.3">
  <img src="https://img.shields.io/badge/Worldgen-Pure%20Rust-ea580c?style=flat-square" alt="Pure Rust Worldgen">
  <img src="https://img.shields.io/badge/Storage-.fworld%20FWRD%20v3-f59e0b?style=flat-square" alt=".fworld Storage">
  <img src="https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later">
</p>

<p>
  <a href="#-v050-pre-release-벤치마크-2026-12-05-재측정">벤치마크</a> ·
  <a href="#-바닐라-263-월드젠-오라클-패리티">월드젠 패리티</a> ·
  <a href="#-핵심-아키텍처--기능">핵심 기능</a> ·
  <a href="#-빠른-시작">빠른 시작</a> ·
  <a href="#-구현-상태">구현 상태</a> ·
  <a href="#-크레이트-구조">크레이트</a> ·
  <a href="docs/README.md">문서 안내</a> ·
  <a href="README.md">English</a>
</p>

</div>

---

## ⚡ v0.5.0 (pre-release) 벤치마크 (`2026-12-05` 재측정)

> 측정 환경: 공유 12-vCPU Intel Xeon Platinum 8358 (`2.60 GHz`), 62 GiB RAM, Linux, OpenJDK
> `25.0.5.1`, `rustc` Edition 2024 (`release`, `lto = "fat"`, `codegen-units = 1`, `mimalloc`).
> 이번 프리릴리즈에서는 이 저장소의 모든 하니스를 `15d4f950`에서 다시 돌렸습니다. 호스트는
> **조용하지 않았습니다**: 1분 부하 평균이 시작 시 `4.74`, 400봇 실행 중 최대 `15.42`,
> `criterion` 종료 시 `5.46`이었으므로 리포트 간 절대값 비교보다 같은 실행 안의 비교를 봐야
> 합니다. 상세 리포트: [2026-12-05 벤치마크](docs/perf/2026-12-05/README.md) ·
> 원시 로그: [`docs/perf/2026-12-05/raw/`](docs/perf/2026-12-05/raw/).

### 1) 동시 접속 (`bots`, 30초 주행, `view=10`)

<p align="center">
  <img src="docs/perf/2026-12-05/bench-bots.png" alt="Ferrite 봇 동시 접속: 접속 p50, 평균 MSPT, 피크 RSS" width="100%">
</p>

모든 실행에서 100/100, 400/400 봇이 접속해 제한 시간까지 주행을 마쳤고, 캐시 히트율은
**98.0–99.9%**였습니다.

| 동시 봇 | 월드 | 접속 `p50` / `p99` | 평균 MSPT | MSPT `p99` | 피크 RSS |
|---:|---|---:|---:|---:|---:|
| 100 | superflat | 3.507 / 5.077 ms | **0.574 ms** | 0.917 ms | 142.9 MiB |
| 100 | fixture | 3.626 / 5.568 ms | **1.988 ms** | 9.709 ms | 222.6 MiB |
| 400 | superflat | 3.872 / 14.721 ms | **1.871 ms** | 8.270 ms | 312.8 MiB |
| 400 | fixture | 3.951 / 15.516 ms | **4.911 ms** | 15.650 ms | 443.3 MiB |

접속 `p50`은 100→400봇에서 3.5–4.0 ms로, 2026-12-02 실행 범위(3.5–3.9 ms) 안에 있습니다.
400봇 fixture는 그 실행보다 11% 높고(4.911 vs 4.424 ms), 400봇 superflat은 5% 낮습니다
(1.871 vs 1.974 ms). 이 네 실행 동안 호스트 부하가 7.7에서 15.4로 올라갔으므로 **틱 시간
변화는 주장하지 않습니다**. 800봇 실행은 다시 돌리지 않았고, 최신 값
(`4.848 / 4.893 ms`)은 [백로그](docs/BACKLOG.md)에 남아 있습니다.

### 2) 월드젠 (`worldgen_bench`, 256청크 × 5회)

<p align="center">
  <img src="docs/perf/2026-12-05/bench-worldgen.png" alt="Ferrite 월드젠 스레드 확장과 12스레드 처리량" width="100%">
</p>

바닐라 26.3 피처와 구조물 20종을 모두 포함한 순수 Rust 월드젠 기준, Overworld는 1→12
스레드에서 **17.1 → 87.4 chunks/s**(5.10×, 효율 42.5%)로 확장되고, 12스레드에서 Nether는
**202.6 chunks/s**, End는 **1,657.1 chunks/s**입니다. 이 실행에서는 11스레드가 가장 빠르므로
(`89.0 chunks/s`) 9스레드부터 포화됩니다. 호스트가 부하 상태여서 절대값은 조용했던 2026-12-02
실행(24.8 → 126.5 chunks/s)보다 낮고, 비교 가능한 부분은 확장 곡선의 모양입니다.

### 3) 스토리지·핫패스 (`flush_bench`)

| 벤치마크 | 측정 결과 |
|---|---|
| Anvil 직렬 Zlib / LZ4 (64청크) | 60.38 ms / 51.86 ms |
| Anvil 4리전 병렬 Zlib / LZ4 | 59.60 ms / 53.90 ms |
| `.fworld` v3 LZ4 전체 / 증분(4/64) / 콜드 로드 / 디코드 | **54.01 ms** / **1.26 ms** / **0.19 ms** / 1.06 ms |
| `.fworld` v3 Zlib 전체 / 증분 / 콜드 로드 / 디코드 | 48.14 ms / 1.91 ms / 0.18 ms / 2.32 ms |
| 200플레이어 청크 팬아웃 (`SharedFrame`) | 70.40 ms → **0.30 ms** (**234.4×**) |
| 1,000회 청크 높이맵 | **16.4 µs/청크** |
| 50,000회 지연 DDA 레이캐스트 | **40.6 ns/레이** |

병렬 Anvil LZ4(53.90 ms)는 이번에도 직렬(51.86 ms)보다 느렸습니다(2026-12-02: 58.07 vs
54.15 ms). 부하 상태의 호스트 결과이므로 측정값 그대로 보고하며 회귀로 주장하지 않습니다.
같은 하니스의 48청크 월드젠 행은 12스레드에서 `99.0 chunks/s`(18.0 → 99.0, 5.49×)였고,
Nether 행(`34.2 chunks/s`)은 128청크 실행(`202.6 chunks/s`) 대비 굶은 값이라 사용하지
않습니다.

### 4) 상태 리스너 (`status_load`, 2,000 연결)

| 모드 | 처리량 | 평균 |
|---|---:|---:|
| 순차 | 8,547.2 req/s | 117.0 µs |
| 파이프라인 | **11,575.7 req/s** | **86.4 µs** |

이번 실행에서 파이프라인은 순차보다 +35.4%였습니다(2026-12-02: +38.3%). 외부 5종
비교(Folia, Pumpkin, Paper, Vanilla)는 하니스가 저장소에 없어 **재실행하지 않았습니다**.
해당 표와 1.0.0 접속/SLP 전/후는 역사 기록인
[2026-12-01 리포트](docs/perf/2026-12-01/README.md)에 남아 있습니다.

이번 프리릴리즈에서 측정된 유일한 월드젠 데이터 변화는 파싱 메모이즈입니다.
`parse_placed`와 `read_json`이 데이터 루트별로 메모이즈되어, 2,726개 바이옴 피처 항목을
바이옴 항목마다가 아니라 한 번만(고유 피처 211개) 파싱하므로
`every_biome_feature_parses`가 **96.6초 → 5.4초(17.9배, 디버그)**가 되었습니다.

---

## 🌍 바닐라 26.3 월드젠 오라클 패리티 (`2026-12-01`)

시드 `777` 바닐라 `26.3` 서버 오라클 월드와 블록·바이옴 단위로 직접 대조한 결과입니다
([상세 보고서](docs/handoff/2026-12-01-worldgen-complete.md)).

| 차원 / 영역 | 검증 항목 | Vanilla | Ferrite | 정확 일치율 |
|---|---|---:|---:|---:|
| **End (106청크)** | `end_stone` / `obsidian` / `iron_bars` / `bedrock` | 821,337 | 821,337 | **100.0000% (0 diffs)** |
| **Nether Biomes (225청크)** | 230,400 바이옴 셀 | 230,400 | 230,400 | **100.0000% (0 diffs)** |
| **Nether Blocks (49청크)** | `glowstone` / 광석류(`quartz`, `gold`, `debris`, `blackstone`) | 15,446 | 15,456 | **100.00% recall** |
| **Frozen Ocean (81청크)** | `snow` / `snow_block` / `ice` / `blue_ice` / `packed_ice` | 18,392 | 18,360 | **99.67% ~ 100.00%** |
| **Overworld 지표면 (15청크)** | 비마을 3,840 컬럼 | 3,840 | 3,840 | **99.974% (1열 차이)** |
| **구조물 실배치** | Jigsaw + 비-Jigsaw **20종 전량**(NBT 15종 + 절차적 5종) | — | **52/52** | **완료** |

Geode(자수정)와 사막 우물은 이제 정확합니다: geode의 층과 수정은 쓰기 반경을 통해 청크
경계까지 기록하고, 우물의 `volume_match` 술어를 포팅했습니다. `every_biome_feature_parses`가
모든 바이옴의 배치 피처를 로드하므로 `Features::load_biomes`가 조용히 버리는 타입은 테스트가
실패합니다. 이제 전부 파싱됩니다: 버섯 들판·어두운 숲의 거대 붉은/갈색 버섯, 러시 케이브의
물에 잠긴 점토 웅덩이, 따뜻한 바다의 산호 나무와 발톱(사용하는 `cuboid`/`random_chance`
배치와 `random_block` 제공자 포함).

저장된 오라클은 안정적인 월드젠 기준이 아닙니다: 같은 시드로 26.3을 새로 돌리면 픽스처
청크 (1,1)에서 Ferrite 대비 48 / 43 / 41 / 127칸으로 서로 다릅니다. 바닐라의 청크 간 장식
순서 자체가 재현 불가능하기 때문에, 오라클 비교는 결정적 통과 기준이 아니라 진단입니다.

---

## ✨ 핵심 아키텍처 & 기능

- **🔀 Folia 스타일 리전 멀티스레딩 (`ferrite-region`)**  
  활성 구역을 독립 리전으로 분할해 병렬 틱 처리하며, 리전 분할·병합 및 크로스 리전
  엔티티·레드스톤·포탈 이동을 소유권 이전 프로토콜로 안전하게 조율합니다.
- **💡 ScalableLux 스타일 병렬 라이팅 풀 (`ferrite-light`)**  
  `--lighting-pool` 활성화 시 전역 `(chunk_x, chunk_z)` 락 순서와 워커별 로컬 엔진으로
  전 높이 라이팅 작업을 결정적 청크 순서로 처리하고, fixture 월드 결과와 대조합니다.
- **💾 `.fworld` (`FWRD` v3) & Anvil 스토리지 (`ferrite-world`)**  
  청크별 독립 압축 레코드와 멀티코어 병렬 NBT 직렬화, `xxh32` 무결성 검증을 지원하는
  기본 `.fworld` 백엔드와 표준 Anvil(`.mca`) 백엔드, `ferrite-convert`
  CLI(`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`)를 제공합니다.
- **🧩 플러그인 생태계: Paper/Spigot/Folia + C-ABI v2 네이티브 (`ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`)**  
  - **Paper/Spigot/Folia `.jar` 호스트**: 10개 핵심 API 클래스(`Player`, `World`, `Server`,
    `ItemMeta`, `Block`, `PlayerInventory`, `PluginManager`, `ConsoleCommandSender`,
    `PersistentDataContainer` 등)의 비-NMS 메서드를 **100% 커버**합니다.
  - **C-ABI v2 네이티브 & 바이트코드 자동 변환기**: `ferrite-plugin-convert auto-build`가
    전체 비-NMS Paper/Spigot/Bukkit API 판별, `.jar`당 최대 64클래스, 중첩 `config.yml` 키
    해석, 멀티 커맨드 분기 및 **19종 C-ABI v1/v2 훅**(`onEnable`/`onDisable`, 이동, 대미지,
    화재 확산, 틱, 텔레포트, 로깅, 블록 변경 등)을 의존성 없는 Rust `cdylib`로 자동
    변환하며, 복잡한 플러그인은 JVM 호스트로 안전하게 폴백합니다. 서버 실행 중
    `plugins/`에 넣은 `.jar`도 같은 방식으로 변환·핫로드되고, 변경된 jar는 다음 폴링에서
    다시 로드됩니다.
- **🎮 바닐라 26.3 게임플레이 100% 레지스트리 커버리지 (`ferrite-entity`, `ferrite-command`)**  
  생존 몹 **90/90**, 전체 엔티티 **161/161**, 블록 엔티티 **49/49**, 인챈트 **43/43**,
  상태효과 **40/40**, 구조물 **52/52**, 바닐라 명령 루트 **94/94**(`91/94` 트리 완전 일치,
  [명령어 현황](docs/COMMANDS-STATUS.md)). `tools/wirecheck` 90종 전 몹 메타데이터
  `ok=200 bad=0`.

---

## 🚀 빠른 시작

필요: **Rust stable**, **Python 3**, 최초 1회 바닐라 데이터 추출용 **Java 25**
(Windows GUI는 Edge WebView2 Runtime 필요).

```sh
source tools/env.sh                        # Linux / Git Bash (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py              # 공식 26.3 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

첫 실행 시 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)에
동의하면 `eula=true`로 수정 후 다시 실행하세요.
Windows에서는 인자 없이 `ferrite-server.exe`를 실행하면 **Tauri 2 GUI** 콘솔이 열립니다
([콘솔/GUI 안내](docs/windows-console.md) · [설정 가이드](docs/CONFIG.md)).

### 빌드 · PGO · 테스트

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

# PGO 최적화 서버 빌드 (Ubuntu / Windows)
bash tools/pgo-release.sh
# pwsh -File tools/pgo-release.ps1
```

---

## 📊 구현 상태

| 구분 | 내용 |
|---|---|
| ✅ **완료 (자동 테스트·오라클·봇 검증)** | 프로토콜 26.3(777)·암호화·서명 채팅·Velocity/Bungee, 리전 멀티스레딩, `.fworld`/Anvil IO, 병렬 라이팅 풀, 순수 Rust 전 차원 월드젠(**52/52 구조물**), **90/90 몹 · 161/161 엔티티 · 49/49 블록 엔티티 · 43/43 인챈트 · 40/40 상태효과**, 레드스톤·피스톤·호퍼·양조·비컨, 네더·엔드 드래곤 전투/게이트웨이, 바닐라 94개 명령 루트, 비-NMS Paper/Bukkit 핵심 API 100% 커버, Ubuntu/Windows PGO 릴리스 파이프라인 |
| ⛔ **수동 검증 대기** | **실제 Minecraft 26.3 클라이언트 화면/UI 수동 검증** ([`docs/manual-checklist.md`](docs/manual-checklist.md)) 및 Windows 실기 Tauri GUI 확인 |

전체 작업 이력과 세부 백로그는 [`docs/BACKLOG.md`](docs/BACKLOG.md)에서 관리합니다.

---

## 📦 크레이트 구조

| 크레이트 | 역할 |
|---|---|
| `ferrite-protocol`, `ferrite-net` | 패킷 코덱(26.3/777), 프레이밍, 암호화, 압축·배치 오프로드, 속도 제한 |
| `ferrite-region` | Folia 스타일 리전라이저 및 리전 스케줄러 |
| `ferrite-world`, `ferrite-light`, `ferrite-worldgen`, `ferrite-nbt` | 청크·`.fworld`/Anvil IO, ScalableLux 병렬 라이팅 풀, 순수 Rust 월드젠, NBT |
| `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | 엔티티·몹 AI, 유체, 메뉴·아이템·레시피·전리품 |
| `ferrite-command`, `ferrite-admin`, `ferrite-profiler` | 명령 디스패처, 게임룰·권한, `/tps`·`/mspt`·`/profile` |
| `ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | Paper/Spigot JVM 호스트(`java/`), C-ABI v2 네이티브 플러그인 로더, `.jar` 바이트코드 변환기 |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | 바닐라 데이터 테이블, 텍스트 컴포넌트, 수학, 설정, 콘솔 |
| `ferrite-server` | 서버 바이너리: CLI/Tauri GUI, 설정, 월드 루프 배선 |

---

## ⚖️ 법적 고지 및 라이선스

- 이 저장소는 **Mojang의 코드나 에셋을 배포하지 않습니다.** 바닐라 데이터는 사용자 환경에서
  공식 서버 jar로부터 로컬 추출(`vanilla/`, gitignore)됩니다. Minecraft는 Mojang Studios의
  상표이며, 이 프로젝트는 Mojang·Microsoft와 무관한 비공식 프로젝트입니다.
- **라이선스**: **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). 출처 및 고지는
  [`NOTICE.md`](NOTICE.md)에 명시되어 있습니다.
