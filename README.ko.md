<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — Folia 스타일 리전 멀티스레딩 기반 순수 Rust Minecraft 26.3 서버">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v0.5.0%20pre--release-e11d48?style=flat-square" alt="v0.5.0 pre-release"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-2024%20edition-f97316?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20protocol%20777-22c55e?style=flat-square" alt="Minecraft 26.3, protocol 777"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later"></a>
  <a href="docs/README.md"><img src="https://img.shields.io/badge/docs-read-64748b?style=flat-square" alt="문서"></a>
</p>

<p>
  <a href="#성능">성능</a> ·
  <a href="#동작-방식">동작 방식</a> ·
  <a href="#바닐라-패리티">바닐라 패리티</a> ·
  <a href="#빠른-시작">빠른 시작</a> ·
  <a href="#크레이트">크레이트</a> ·
  <a href="docs/README.md">문서</a> ·
  <a href="README.md">English</a>
</p>

<p><sub>몹 <b>90/90</b> · 엔티티 <b>161/161</b> · 구조물 <b>52/52</b> · 명령 루트 <b>94/94</b></sub></p>

</div>

> Ferrite는 공식 서버 jar에서 추출한 데이터를 기준으로 바닐라 동작을 재현하면서, 세계를 독립
> 리전으로 나눠 병렬로 틱하는 **Minecraft Java 26.3 (프로토콜 777)** 서버입니다. Mojang과 무관한
> 비공식 프로젝트이며, 순수 Rust로 처음부터 작성했습니다.

## 왜 Ferrite인가

| | |
|---|---|
| **기본이 병렬** | 세계를 소유권이 명확한 리전으로 분할합니다. 리전 분할·병합, 엔티티 이동, 레드스톤, 포탈은 전역 틱 락 대신 핸드오프 프로토콜로 경계를 넘습니다. |
| **바닐라가 곧 명세** | 지형, 바이옴, 구조물, 전리품, 레시피, 블록 동작은 26.3 데이터 리포트에서 나옵니다. 월드젠은 바닐라 오라클과 블록 단위로 대조합니다. |
| **처음부터 네이티브** | 프로토콜 코덱, 암호화, 청크 스토리지, 라이팅, 엔티티 AI, 명령 트리, Paper/Spigot 플러그인 호스트가 모두 프로세스 안의 Rust입니다. JVM 없이 단일 바이너리로 실행됩니다. |

## 성능

`2140fbf6` (2026-12-06), 공유 12-vCPU Xeon 8358에서 측정했습니다. 저장소의 모든 하니스를 다시
돌렸고, 원시 로그와 전체 방법은
[**상세 벤치마크 리포트**](docs/perf/2026-12-06/README.md)에 있습니다.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-overview.png" alt="Ferrite 벤치마크 개요: 봇 부하별 MSPT, 접속 지연, 월드젠, 증분 플러시" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06/bench-bots.png" alt="Ferrite 봇 동시 접속: 100/400봇의 평균·p99 MSPT, 접속 지연, 피크 RSS, CPU" width="100%">
</p>

400봇에서 fixture 월드는 틱당 평균 **4.661 ms**(`p99 18.243 ms`), superflat 월드는 **2.166 ms**이며
접속 `p50`은 **3.974 ms**로 유지됩니다. 400/400 클라이언트가 모두 접속해 30초 주행을 마쳤습니다.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-worldgen.png" alt="12스레드까지 확장되는 순수 Rust 월드젠과 차원별 처리량" width="100%">
</p>

월드젠은 순수 Rust입니다. Overworld 전체 피처와 구조물 20종을 포함해 12스레드에서
**92.0 chunks/s** (1스레드 대비 **5.26×**), Nether **202.8 chunks/s**, End **1,632 chunks/s**입니다.
스토리지는 실행 중인 서버를 가볍게 유지합니다. `.fworld` v3 증분 플러시는 더티 청크 4개에
**1.28 ms**, SharedFrame 브로드캐스트는 200명 청크 팬아웃을 **68.33 ms에서 0.36 ms**로 줄입니다.
호스트가 부하 상태(1분 부하 샘플 6.4–9.7)였으므로 같은 실행 안의 행끼리 비교해야 하며, 리포트는 모든
표에 부하를 함께 적습니다.

<details>
<summary><b>전체 벤치마크 표</b> — 봇, 스토리지, 마이크로벤치마크, 상태 리스너</summary>

<br>

| 부하 | 월드 | 접속 `p50` / `p99` | 평균 MSPT | MSPT `p99` | 피크 RSS |
|---|---|---:|---:|---:|---:|
| 100 | superflat | `3.627 / 10.369 ms` | **`0.572 ms`** | `0.962 ms` | `146.8 MiB` |
| 100 | fixture | `3.520 / 9.695 ms` | **`1.898 ms`** | `10.580 ms` | `233.0 MiB` |
| 400 | superflat | `3.887 / 12.861 ms` | **`2.166 ms`** | `11.596 ms` | `288.8 MiB` |
| 400 | fixture | `3.974 / 11.986 ms` | **`4.661 ms`** | `18.243 ms` | `446.2 MiB` |

| 스토리지 경로 | 결과 |
|---|---:|
| `.fworld` v3 LZ4 전체 저장 / 증분 / 콜드 로드 | `55.01 ms` / **`1.28 ms`** / `0.23 ms` |
| Anvil 직렬 Zlib / LZ4 (64청크) | `66.05 ms` / `54.52 ms` |
| 200플레이어 청크 팬아웃 (`SharedFrame`) | `68.33 ms` → **`0.36 ms`** (**189.8×**) |
| 지연 DDA 레이캐스트 | **`40.1 ns/ray`** |
| 상태 리스너, 순차 / 파이프라인 | `8,574.8` / **`10,909.6 req/s`** |

전체 표와 그래프: [2026-12-06 벤치마크 리포트](docs/perf/2026-12-06/README.md).

</details>

## 동작 방식

```mermaid
flowchart LR
  C["Minecraft 26.3 클라이언트<br/>프로토콜 777"] --> N["ferrite-net<br/>프레이밍 · 암호화 · 로그인"]
  N --> R["ferrite-region<br/>리전라이저 + 병렬 스케줄러"]

  R --> E["ferrite-entity<br/>몹 · AI · 길찾기"]
  R --> W["ferrite-world<br/>청크 · .fworld / Anvil"]
  R --> L["ferrite-light<br/>ScalableLux 스타일 워커 풀"]
  R --> G["ferrite-worldgen<br/>순수 Rust 지형 + 구조물"]

  W --> D[("월드 데이터")]
  P["Paper / Spigot / Folia .jar"] --> H["ferrite-plugin-host<br/>JVM 호스트 + C-ABI v2"]
  H --> R
```

- **하나의 월드 루프가 아닌 리전.** 활성 청크는 엔티티와 블록 업데이트를 소유하는 리전으로
  묶입니다. 각 리전은 스케줄러 스레드에서 틱하며, 이미 바쁜 리전을 기다리지 않습니다.
- **결정적인 라이팅.** `--lighting-pool`은 전 높이 라이팅 작업을 고정된 청크 순서로 워커별
  엔진에 분배하고, 결과를 픽스처 월드와 대조합니다.
- **증분 플레이를 위한 스토리지.** `.fworld`(`FWRD` v3)는 청크마다 압축 레코드 하나와 `xxh32`
  체크섬을 저장하므로, 더티 청크 4개를 저장하면 레코드 4개만 다시 씁니다. 표준 Anvil(`.mca`)과
  `ferrite-convert` CLI(`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`)도
  포함합니다.
- **실전 플러그인 경로.** Paper/Spigot/Folia 플러그인은 내장 JVM 호스트에서 실행되며, 핵심
  Bukkit/Paper API 10개 클래스의 비-NMS 메서드를 **100%** 커버합니다. 바이트코드 변환기는
  C-ABI v1/v2 훅 19종을 의존성 없는 Rust `cdylib`로 변환할 수 있고, 실행 중 `plugins/`에 넣은
  `.jar`도 변환·핫로드됩니다.

## 바닐라 패리티

시드 `777` 바닐라 26.3 오라클과 블록·바이옴 단위로 대조했습니다. 전체 방법과 주의사항은
[월드젠 핸드오프](docs/handoff/2026-12-01-worldgen-complete.md)에 있습니다.

| 영역 | 바닐라 대조 항목 | 결과 |
|---|---|---:|
| End, 106청크 | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (821,337 / 821,337) |
| Nether 바이옴, 225청크 | 바이옴 셀 230,400개 | **100.0000%** |
| Nether 블록, 49청크 | glowstone, quartz, gold, debris, blackstone | **100.00% recall** |
| Frozen Ocean, 81청크 | snow, ice, packed/blue ice | **99.67–100%** |
| Overworld 지표면, 15청크 | 비마을 컬럼 3,840개 | **99.974%** (1컬럼) |
| 구조물 | Jigsaw + 비-Jigsaw 20종 전량 | **52/52** |

저장된 오라클은 결정적 통과 기준이 아니라 진단입니다. 같은 시드로 바닐라를 새로 돌려도 청크 간
장식 순서가 재현되지 않아 픽스처 청크에서 결과가 서로 달라집니다.

## 빠른 시작

**Rust stable**, **Python 3**, 최초 1회 바닐라 데이터 추출용 **Java 25**가 필요합니다. Windows
GUI는 WebView2 런타임이 추가로 필요합니다.

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py                # 26.3 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

첫 실행 시 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)에
동의하면 `eula=true`로 수정 후 다시 실행하세요. Windows에서 `--headless` 없이 실행하면
**Tauri 2 GUI**가 열립니다([설정 가이드](docs/CONFIG.md)).

```sh
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # PGO 빌드 (pwsh -File tools/pgo-release.ps1)
```

## 크레이트

| 크레이트 | 역할 |
|---|---|
| `ferrite-protocol`, `ferrite-net` | 패킷 코덱(26.3/777), 프레이밍, 암호화, 압축 오프로드, 속도 제한 |
| `ferrite-region` | Folia 스타일 리전라이저와 리전 스케줄러 |
| `ferrite-world`, `ferrite-light`, `ferrite-worldgen`, `ferrite-nbt` | 청크, `.fworld`/Anvil IO, 라이팅 풀, 순수 Rust 월드젠, NBT |
| `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | 엔티티와 AI, 유체, 메뉴, 아이템, 레시피, 전리품 |
| `ferrite-command`, `ferrite-admin`, `ferrite-profiler` | 명령 디스패처, 게임룰·권한, `/tps`, `/mspt`, `/profile` |
| `ferrite-plugin-host`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | Paper/Spigot JVM 호스트, C-ABI v2 로더, `.jar` 변환기 |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | 바닐라 데이터 테이블, 텍스트 컴포넌트, 수학, 설정, 콘솔 |
| `ferrite-server` | 바이너리: CLI/Tauri GUI, 설정, 월드 루프 배선 |

## 상태

| | |
|---|---|
| ✅ **검증 완료** | 프로토콜 26.3/777, 암호화, 서명 채팅, Velocity/Bungee, 리전 멀티스레딩, `.fworld`/Anvil IO, 병렬 라이팅, 전 차원 순수 Rust 월드젠(구조물 52/52), 몹 90/90, 엔티티 161/161, 블록 엔티티 49/49, 인챈트 43/43, 상태효과 40/40, 레드스톤·피스톤·호퍼·양조·비컨, 네더·엔드 전투, 명령 루트 94개, 비-NMS Paper/Bukkit API 커버, Ubuntu/Windows PGO 릴리스 |
| ⛔ **수동 검증 대기** | 실제 Minecraft 26.3 클라이언트 화면/UI 검증([체크리스트](docs/manual-checklist.md))과 Windows Tauri GUI |

전체 작업 이력은 [`docs/BACKLOG.md`](docs/BACKLOG.md), 명령 커버리지는
[`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)에서 관리합니다.

## 법적 고지

Ferrite는 **Mojang의 코드나 에셋을 배포하지 않습니다.** 바닐라 데이터는 사용자 환경에서 공식
서버 jar로 추출해 `vanilla/`(gitignore)에 둡니다. Minecraft는 Mojang Studios의 상표이며, Ferrite는
Mojang·Microsoft와 무관한 비공식 프로젝트입니다.

**GPL-3.0-or-later**로 배포됩니다([`LICENSE`](LICENSE)). 출처 표기는
[`NOTICE.md`](NOTICE.md)에 있습니다.
