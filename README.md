<div align="center">

# Ferrite

**Folia 스타일 리전 멀티스레딩 기반 순수 Rust Minecraft Java 26.3 서버**  
<sub>단일 틱 루프 병목을 없애고 바닐라 26.3 코어를 네이티브 Rust 병렬 아키텍처로 구현했습니다.</sub>

<p>
  <img src="https://img.shields.io/badge/Rust-Edition%202024-f97316?style=flat-square&logo=rust" alt="Rust Edition 2024">
  <img src="https://img.shields.io/badge/Minecraft-26.3%20(Protocol%20777)-22c55e?style=flat-square" alt="Minecraft 26.3">
  <img src="https://img.shields.io/badge/Worldgen-Pure%20Rust-ea580c?style=flat-square" alt="Pure Rust Worldgen">
  <img src="https://img.shields.io/badge/Storage-.fworld%20RAM--Blob-f59e0b?style=flat-square" alt=".fworld Storage">
  <img src="https://img.shields.io/badge/License-GPL--3.0--or--later-3b82f6?style=flat-square" alt="GPL-3.0-or-later">
</p>

<p>
  <a href="#-벤치마크-ferrite-vs-folia--paper--purpur--leaf">벤치마크</a> ·
  <a href="#-핵심-기능">핵심 기능</a> ·
  <a href="#-빠른-시작">빠른 시작</a> ·
  <a href="#-구현-상태">구현 상태</a> ·
  <a href="#-크레이트-구조">크레이트</a> ·
  <a href="docs/CONFIG.md">설정 가이드</a> ·
  <a href="README.en.md">English</a>
</p>

</div>

---

## ⚡ 벤치마크: Ferrite vs Pumpkin · Folia · Paper · Vanilla (2026-11-25)

> **2026-11-25 최신 전체 비교 측정 (SLP·Wire 최적화 반영)**: 12-vCPU Xeon Platinum 8358 (`2.60GHz`), 62 GiB RAM, Linux, OpenJDK `25.0.5.1`, `rustc 1.100.0` (Edition 2024, `lto = "fat"`) 환경에서 **Minecraft Java 26.3 (Protocol 777)** 동일 조건(`seed=0` 야생 월드, `view-distance=8`, `compression=256`, `online-mode=false`)으로 **Ferrite**, **Pumpkin 0.2.2+26.3-26.60**, **Folia 26.3**, **Paper 26.3**, **Vanilla 26.3** 5종을 직접 측정했습니다.

<p align="center">
  <img src="docs/perf/2026-11-25/detailed-comparison.svg" alt="Ferrite vs Pumpkin, Folia, Paper, Vanilla 26.3 — Detailed Benchmark (2026-11-25)" width="100%">
</p>

### 5종 서버 비교 (`seed=0` 야생 월드, `view=8`, `2026-11-25` 실측)

| 측정 항목 | Ferrite (Rust) | Pumpkin 0.2.2 (Rust) | Folia 26.3 (Java) | Paper 26.3 (Java) | Vanilla 26.3 (Java) |
|---|---:|---:|---:|---:|---:|
| **콜드 부팅 준비 시간** | **`118.2 ms`** | `145.6 ms` | `12,758.2 ms` | `13,331.4 ms` | `9,106.0 ms` |
| **유휴(Idle) `VmRSS`** | `203.70 MB` | **`65.55 MB`** | `2,131.01 MB` | `2,209.87 MB` | `1,735.89 MB` |
| **SLP `c=1` (200회)** | **`4,026.9/s`** *(p50 0.19 ms)* | `3,492.1/s` *(p50 0.23 ms)* | `925.3/s` *(p50 0.94 ms)* | `976.5/s` *(p50 0.90 ms)* | `1,139.6/s` *(p50 0.75 ms)* |
| **SLP `c=32` (500회)** | **`7,057.0/s`** *(p50 2.87 ms)* | `5,806.7/s` *(p50 3.58 ms)* | `4,663.3/s` *(p50 6.66 ms)* | `3,660.2/s` *(p50 7.06 ms)* | `3,760.7/s` *(p50 6.40 ms)* |
| **SLP `c=64` (2,000회)** | **`7,203.2/s`** *(p50 5.83 ms)* | `6,241.0/s` *(p50 7.28 ms)* | `4,614.5/s` *(p50 10.83 ms)* | `4,917.3/s` *(p50 10.25 ms)* | `5,131.0/s` *(p50 8.79 ms)* |
| **20명 Play 진입 (`p50`)** | **`10.13 ms`** | `28.62 ms` | `2,885.95 ms` | `1,491.55 ms` | `1,861.44 ms` |
| **50명 Play 진입 (`p50`)** | **`17.31 ms`** | `74.74 ms` | `1,697.07 ms` | `424.39 ms` | `148.93 ms` |
| **100명 Play 진입 (`p50` / `p99`)** | **`35.72 / 52.96 ms`** *(100/100)* | `113.98 / 219.90 ms` *(100/100)* | `3,427.23 / 6,571.28 ms` *(100/100)* | `602.62 / 2,526.74 ms` *(100/100)* | `181.73 / 730.64 ms` *(100/100)* |
| **100명 피크 `VmRSS`** | **`550.45 MB`** | `624.95 MB` | `2,526.85 MB` | `2,585.61 MB` | `2,095.33 MB` |

### `ferrite-server` E2E 부하 테스트 (`bots`, `view=10`, `--lighting-pool`, `2026-11-25`)

| 워크로드 / 동시 봇 | 접속 / 완주 | 접속 `p50` / `p99` | 평균 / `p99` MSPT | RSS | CPU |
|---|---:|---:|---:|---:|---:|
| **`superflat` 50봇** | 50 / 50 | **44.07 / 45.27 ms** | **0.601 / 0.914 ms** | **154.1 MiB** | 16.0% |
| **`fixture` 50봇** | 50 / 50 | **44.02 / 45.47 ms** | **0.868 / 8.555 ms** | **262.4 MiB** | 16.0% |
| **`superflat` 200봇** | 200 / 200 | **44.04 / 49.09 ms** | **1.339 / 2.033 ms** | **199.1 MiB** | 162.7% |
| **`fixture` 200봇** | 200 / 200 | **44.05 / 53.21 ms** | **1.458 / 9.134 ms** | **362.4 MiB** | 157.4% |
| **`superflat` 400봇** | 400 / 400 | **44.44 / 51.88 ms** | **2.816 / 9.483 ms** | **317.3 MiB** | 583.8% |
| **`fixture` 400봇** | 400 / 400 | **44.33 / 63.40 ms** | **2.399 / 14.556 ms** | **504.1 MiB** | 571.9% |

- **`2026-11-28` 800봇 상세 재측정 (Ferrite 단독)**: `view=10` 800봇 still에서 `superflat` **`6.012 ms`** / `fixture` **`6.448 ms`** 평균, p99 **`20.399 / 28.555 ms`**, 800/800, RSS `625.8 / 907.2 MiB`, CPU `826 / 839%`. 같은 조건 400봇은 `3.225 / 2.981 ms`. 이 측정에서 2026-11-25 대비 **17x `survival_tick` 회귀**(빈 갑옷 4칸의 인챈트를 매 틱 재스캔)를 찾아 수정했고, 수정 전 800봇은 `105.6 / 106.8 ms`였습니다. 상세·bisect·원자료: [2026-11-28 리포트](docs/perf/2026-11-28/800-bots.md). Folia·Paper·Vanilla·Pumpkin 등 다른 서버는 저장소에 jar/서버 구성이 없어 이번에 재실행하지 않았습니다.
- **순수 Rust 월드젠 스케일링 (`worldgen_bench`, `2026-11-30`, 정확한 광석 단계 포함)**: Overworld `1T 27.0/s (p50 34.7 ms) → 4T 96.1/s (89.0% 효율) → 12T 141.2/s (5.23x, 43.6% 효율)`, Nether `12T 1,145.0/s (0.873 ms/chunk)`, End `12T 11,318.0/s (0.088 ms/chunk)`. 2026-11-27의 Overworld 2,310.9/s에 비해 약 16배 느립니다. 단일 스레드 청크당 2.8 → 7.7(카버·Beardifier) → 21.7(머티리얼 시스템) → 37.1 ms(정확한 광석 단계)로, 광석 단계는 그중 약 1.7배입니다(바닐라 일치를 위한 비용, [상세](docs/bench-2026-11-30.md)).
- <sub>이전 기록(근사 장식 단계): 2026-11-27 Overworld `1T 352.6/s → 12T 2,310.9/s`, Nether `12,726.1/s`, End `22,780.4/s`</sub>
- **엔진 핫패스 (`flush_bench`, `2026-11-27`)**: Anvil 1-리전 LZ4 64청크 **`2.37 ms`**, 4-리전 병렬 LZ4 **`2.31 ms`** (`2.74x`), `.fworld` v3 LZ4 풀 저장 **`2.98 ms`** · 풀 디코드 **`0.97 ms`**, 200인 청크 팬아웃 **`0.20 ms`** (**192.4x**), `1,000x` 하이트맵 재계산 **`12.25 ms`** (`12.2 us/chunk`), `50,000x` 레이캐스트 **`1.24 ms`** (`24.9 ns/ray`)
- <sub>최신 800봇 리포트: [2026-11-28 회귀 분석·상세 측정](docs/perf/2026-11-28/800-bots.md) · 5종 비교: [2026-11-25 종합 벤치마크 리포트](docs/perf/2026-11-25/README.md) · 과거 기록: [2026-11-24 리포트](docs/perf/2026-11-24/README.md) · [2026-11-23 리포트](docs/perf/2026-11-23/server-comparison.md)</sub>


---

## ✨ 핵심 기능

### 🔀 Folia 스타일 리전 멀티스레딩 (`ferrite-region`)
월드 내 서로 떨어진 활성 구역을 독립적인 리전으로 분할해 병렬 틱 처리하며, 리전 병합·분할 및 크로스 리전 엔티티/레드스톤/포탈 이동을 소유권 이전 프로토콜로 안전하게 조율합니다. 4,096청크 홀더 배치 변경 시 코디네이터 시그널 시간을 `13.00 ms → 2.64 ms`로 단축했습니다.

### 🌍 순수 Rust 병렬 월드젠 (`ferrite-worldgen`)
별도 JVM 프로세스 없이 Overworld, Nether, End 지형과 바이옴, 동굴, 구조물(Jigsaw·장식)을 멀티코어로 직접 생성합니다(레거시 `ferrite-jvm` 호스트 제거 완료).

**바닐라 패리티(솔직한 현황)**: 시드 777 실서버와 블록 단위로 대조한 결과이며, 완전 일치가 아닙니다.
- 일치에 가까움: `underground_ores`·디스크 단계(광석 계열 블록 약 99.3%, 점토 디스크 13/13), 앰시스트 지오드(`GeodeFeature` 정확 배치), 지형 표면(청크당 대부분 240/256 열 이상), 바이옴(오라클 청크 중심 기준).
- **불일치**: 석탄 5,364/6,050(광맥 통째로 밀린 출발 청크가 있음, 동굴 공기 몇 칸 차이가 원인으로 의심되나 미증명) · 동굴/대수층 유체 차이(오라클 청크에서 지하 y -38 부근 물이 우리 쪽엔 공기) · 마을 청크 38,22 석탄 43/104 · 스트롱홀드 벽돌 변형 83%와 구조물 상자 바깥 `cave_air` 1~2칸 · 네더 바이옴 동점 23건(바닐라 비결정적) · 지형 표면 일부 열 ±1.
- **미구현(근사)**: 나무, 풀·꽃, 샘, 호수, 빙산 등 나머지 장식 단계.
- 상세와 재현 방법: [`docs/worldgen-parity-2026-11-29.md`](docs/worldgen-parity-2026-11-29.md)

### 💡 ScalableLux 스타일 병렬 라이팅 풀 (`ferrite-light`)
`--lighting-pool` 활성화 시 `(chunk_x, chunk_z)` 전역 락 순서와 워커별 로컬 엔진을 사용해 락 경합 없이 청크 조명을 병렬 재계산합니다. 12개 전체 높이(`-4..=19`) 작업 기준 **8워커 5.23x 가속**을 달성했고, `201,326,592`개 블록/종류 대조에서 오차 0건을 검증했습니다. [라이팅 벤치 →](docs/perf/2026-11-21/lighting-bench.md)

### 💾 `.fworld` (`FWRD` v3) RAM-Blob & Anvil 스토리지 / 고속 네트워크 (`ferrite-world`, `ferrite-net`)
- **영구 저장 백엔드 (비저장 인메모리 모드 제거)**:
  - `--storage fworld` (기본값, `.fworld` / `FWRD` v3): 청크별 독립 압축 레코드(`FworldColdStore`) + 스트리밍 디코딩으로 RAM 상주 메모리를 절약하면서 미변경 청크 재압축 없이 일괄 병렬 NBT 직렬화·압축 후 즉시 원자적 저장하며, 멀티코어 병렬 압축/해제·`xxh32` 무결성 체크섬·사전 크기 상한 검증을 수행합니다(64청크 LZ4 저장 **`3.85 ms`** — 직렬 Anvil `41.18 ms` 대비 **10.71x**, 증분 4/64청크 저장 **`0.84 ms`**, 콜드 로드 **`0.08 ms`**).
  - `ferrite-convert` CLI: `anvil-to-fworld`, `fworld-to-anvil`, `snapshot <IN> <BACKUP_DIR> [--keep N]`, `verify <IN>` (전체 청크 `xxh32`·압축 해제 무결성 검사), `recompress <IN> <OUT> --compression <lz4|zlib|gzip|none>` 지원.
  - `--storage anvil`: 최대 8-리전 병렬 플러시(`2.62x`–`7.67x` LZ4), `Arc<Chunk>` Copy-on-Write 청크 스냅샷, `RwLock` + `O(1)` 좌표 인덱싱 캐시를 지원하는 표준 Anvil(`mca`) 호환 저장소. [설정 가이드 →](docs/CONFIG.md)

### 🧩 플러그인 생태계: Paper/Spigot JVM 호스트 + C-ABI v2 네이티브 동적 플러그인 (`ferrite-dynamic-plugins`, `ferrite-plugin-convert`)
- **순수 바닐라 코어 + 사용자 주도 플러그인**: 내장 기본 플러그인 없이 사용자가 직접 변환한 C-ABI v2 네이티브 플러그인(`plugins/native/*.so|.dll|.dylib`)과 Paper/Spigot `.jar` 플러그인(`plugins/*.jar`, `--plugin-host jvm`)을 실행합니다.
- **JVM 바이트코드 자동 변환 (`auto-convert-native = true` / `ferrite-plugin-convert auto-build`)**: 단순 명령어·이벤트 리스너 기반 `.jar` 플러그인을 바이트코드 수준에서 분석해 무의존성 Rust C-ABI v2 `cdylib`로 자동 빌드하며, 복잡한 Paper/NMS 플러그인은 자동으로 JVM 호스트에 안전 폴백합니다.
- **네트워크 파이프라인**: `libdeflate` 레벨 1–12 압축·비압축성 패킷 자동 생략, **1회 압축 팬아웃(`Outbound::SharedFrame`)**·**스레드 로컬 패킷 스크래치 직렬화** 및 **`GlobalRegion` 경량 `TickPlayer`/`AddEntity` 캐시**로 다수 플레이어 브로드캐스트 및 **청크 패킷(`level_chunk_with_light`) 스트리밍 중복 압축 제거**, `4 KiB` 이상 배치 블로킹 풀 오프로드(128연결 p99 `184.7 ms → 35.5 ms`), IP별 연결 토큰 버킷·채팅/명령어 속도 제한·최대 연결 수 제한·30초 keepalive/configuration 타임아웃·세션 인증 HTTP 타임아웃(5초/10초) 내장. [오프로드 설계 →](docs/NET-WRITER-OFFLOAD.md)

### 🎮 바닐라 26.3 게임플레이 & 최적화 (`ferrite-entity`, `ferrite-command`, `ferrite-net`)
**공식 바닐라 26.3 레지스트리 100% 커버리지 달성**: 생존 몹 **90/90종**, 전체 엔티티 **161/161종**(22종 보트·상자 보트·대나무 뗏목, 7종 기능성 광산수레 TNT 기폭/호퍼 흡입, 실제 `lightning_bolt` 엔티티+자연 뇌우 낙뢰/피뢰침 유도/몹 변환, 디스플레이·상호작용·마네킹·아이템 액자·갑옷 거치대 등), 블록 엔티티 **49/49종**(엔더 상자 27슬롯 영속화·조각된 책장·전달체 42블록 프레임·스컬크 촉매/비명체 워든 소환/센서·고고학 솔질·독서대·장식된 항아리·크리킹 심장·종·크래프터·배너/머리/동상/선반 등), 인챈트 **43/43종**(효율·호흡·물갈퀴·차가운 걸음·신속한 잠행·귀속의 저주·찌르기·다중 발사·관통·빠른 장전·돌풍·돌진 포함), 상태효과 **40/40종**, 월드젠 구조물 **52/52종**(바이옴별 마을·폐광·해양 유적·묻힌 보물·트레일 유적·네더 요새/화석·엔드 도시·26.3 야영지 18종 포함), 게임룰 28종 실동작, 특수 아이템/블록(겉날개 폭죽 부스트·플레이어 쇠뇌·뼈가루·스펀지 65블록 흡수/네더 건조·리스폰 앵커·가루눈 동상/가죽 면역·구리 전구·염소 뿔) 및 바닐라 94개 명령어 루트를 구현했습니다. 공식 26.3 코덱 검증(`tools/wirecheck`)에서 **90종 전 몹 메타데이터 `ok=200 bad=0`** 및 **워크스페이스 테스트 `2,547 passed / 0 failed`**를 확인했습니다. [명령어 현황 →](docs/COMMANDS-STATUS.md)

---

## 🚀 빠른 시작

필요: **Rust stable** (`rust-toolchain.toml`은 Linux GNU 고정, Windows/macOS는 `RUSTUP_TOOLCHAIN=stable`), **Python 3**, 최초 1회 바닐라 데이터 추출용 **Java 25**. (Windows GUI 실행 시 Edge WebView2 Runtime 필요)

```sh
source tools/env.sh                        # Windows Git Bash (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py              # 공식 26.3 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

처음 실행하면 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)를 읽고 동의하는 경우 직접 `eula=true`로 수정한 뒤 다시 실행하세요.  
Windows에서는 인자 없이 `ferrite-server.exe`를 실행하면 **Tauri 2 GUI** 콘솔이 열리며, `--headless` 또는 Linux 환경에서는 표준 입출력 콘솔로 동작합니다. [콘솔/GUI 안내 →](docs/windows-console.md)

### 테스트 및 검증

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

---

## 📊 구현 상태

| 구분 | 내용 |
|---|---|
| ✅ **동작 (봇·자동 테스트 검증)** | 로그인·암호화·서명 채팅·Proxy 포워딩(Velocity/Bungee), 리전 멀티스레딩, `.fworld`/Anvil IO·병렬 라이팅·순수 Rust 월드젠(**52/52 구조물**), 인벤토리·제작·컨테이너(**49/49 블록 엔티티**), **90/90 몹 · 161/161 엔티티 · 43/43 인챈트 · 40/40 상태효과**, 겉날개·쇠뇌·뼈가루·스펀지·리스폰 앵커·가루눈·자연 낙뢰, 레드스톤·호퍼·피스톤·디스펜서/명령 블록·양조·비컨, 네더·엔드 포탈·드래곤 전투/게이트웨이, 26.3 플레이 패킷 및 94개 명령 루트([명령어 현황](docs/COMMANDS-STATUS.md)) |
| 🟡 **부분 구현** | 피스톤 애니메이션·드래곤 돌진/화염구 근사([`docs/pistons.md`](docs/pistons.md), [`docs/end-dimension.md`](docs/end-dimension.md)), 일부 몹 세부 골 패리티([`docs/mob-ai-parity.md`](docs/mob-ai-parity.md)) |
| ⛔ **미완료** | **실제 Minecraft 26.3 클라이언트 화면/UI 수동 검증** ([`docs/manual-checklist.md`](docs/manual-checklist.md)) — 모든 자동 검증은 프로토콜 봇·코덱 대조 기준입니다. |

남은 작업과 로드맵은 [`docs/BACKLOG.md`](docs/BACKLOG.md)에서 단일 관리합니다.

---

## 📦 크레이트 구조

| 크레이트 | 역할 |
|---|---|
| `ferrite-protocol`, `ferrite-net` | 패킷 코덱(26.3/777), TCP 프레이밍, 암호화, 압축·배치 오프로드, 속도 제한 |
| `ferrite-region` | Folia 스타일 리전라이저 및 리전 스케줄러 |
| `ferrite-world`, `ferrite-light`, `ferrite-worldgen`, `ferrite-nbt` | 청크·`.fworld`/Anvil IO, ScalableLux 병렬 라이팅 풀, 순수 Rust 월드젠, NBT |
| `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | 엔티티·몹 AI, 유체, 메뉴·아이템·레시피·전리품 |
| `ferrite-command`, `ferrite-admin`, `ferrite-profiler` | 명령 디스패처, 게임룰·권한, `/tps`·`/mspt`·`/profile` |
| `ferrite-dynamic-plugins`, `ferrite-plugin-convert` | C-ABI v1/v2 동적 플러그인 로더, Paper `.jar` 스캐폴딩·바이트코드 자동 네이티브 변환기 |
| `ferrite-data`, `ferrite-text`, `ferrite-math`, `ferrite-config`, `ferrite-console` | 바닐라 데이터 테이블, 텍스트 컴포넌트, 수학, 설정, 콘솔 |
| `ferrite-server` | 서버 바이너리: CLI/Tauri GUI, 설정, 월드 루프 배선 |

---

## ⚖️ 법적 고지 및 라이선스

- 이 저장소는 **Mojang의 코드나 에셋을 배포하지 않습니다.** 바닐라 데이터는 사용자 환경에서 공식 서버 jar로부터 로컬 추출(`vanilla/`, gitignore)됩니다. Minecraft는 Mojang Studios의 상표이며, 이 프로젝트는 Mojang·Microsoft와 무관한 비공식 프로젝트입니다.
- **라이선스**: **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Paper·Folia·Lithium 등 GPL/LGPL 기반 최적화 설계 및 코드를 참고/포팅하기 위해 GPLv3를 채택했으며, 출처는 [`NOTICE.md`](NOTICE.md)에 명시되어 있습니다.
