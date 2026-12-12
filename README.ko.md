<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — Rust로 작성한 Minecraft Java 26.3 서버">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.2.6-e11d48?style=flat-square" alt="v1.2.6"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Edition%202024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust Edition 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20Proto%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, 프로토콜 777"></a>
  <a href="#워크스페이스-28개-크레이트"><img src="https://img.shields.io/badge/workspace-28%20crates-3f3f46?style=flat-square" alt="28개 워크스페이스 크레이트"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows 데스크톱 앱"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#핵심-결과">핵심 결과</a> ·
  <a href="#빠른-시작-및-배포">빠른 시작</a> ·
  <a href="#핵심-특징">핵심 특징</a> ·
  <a href="#성능">성능</a> ·
  <a href="#ferrite가-더-빠른-이유">빠른 이유</a> ·
  <a href="#윈도우-앱">윈도우 앱</a> ·
  <a href="#아키텍처">아키텍처</a> ·
  <a href="#바닐라-패리티">바닐라 패리티</a> ·
  <a href="#워크스페이스-28개-크레이트">크레이트</a> ·
  <a href="docs/README.md">문서</a> ·
  <a href="README.md">English</a>
</p>

</div>

> [!NOTE]
> **Ferrite**는 순수 Rust로 처음부터 작성한 비공식 **Minecraft Java 26.3 (프로토콜 777)** 서버입니다.
> 월드를 독립된 리전으로 나누어 Folia 방식으로 병렬 틱합니다.
> 바닐라 동작은 공식 26.3 서버 jar에서 추출한 데이터로 그대로 재현합니다.

## 핵심 결과

2026-12-11, 공유 12-vCPU Xeon 8358 측정. 월드젠을 제외하면 낮을수록 좋습니다.

| 지표 | v1.2.4 | v1.2.3 대비 |
|---|---:|---:|
| 800봇 · view 10, 평균 틱 | **19.72 ms** | −37% (31.38 ms) |
| 800봇 · view 10, p99 틱 | **36.25 ms** | −37% (57.20 ms) |
| 1,000봇 · view 2, 평균 / p99 틱 | **7.49 / 20.81 ms** | −26% / −27% |
| 월드젠, 오버월드, 12스레드 | **133.4 chunks/s** | +27% (104.7) |
| 100봇 접속 p50 | **3.72 ms** | +2% (노이즈) |
| 100봇 피크 RSS | **135.9 MiB** | +1% |
| 청크 팬아웃, 200명 | **195.2×** 빠름 (`69.34 → 0.36 ms`) | SharedFrame 대 소켓별 zlib |

목표였던 월드젠 1,000 chunks/s는 **달성하지 못했습니다**. 400봇 Superflat 평균은 +9% 움직였고 공유 호스트의 노이즈 범위입니다.
전체 매트릭스와 원시 로그: [v1.2.4 리포트](docs/perf/v1.2.4/README.md).

**다른 서버와 비교** (상세와 한계: [Ferrite가 더 빠른 이유](#ferrite가-더-빠른-이유)):

| | Ferrite | 다른 서버 | 출처 |
|---|---:|---:|---|
| 100봇 접속 p50 | **45.59 ms** (1.2.0) | Paper 602.62 ms, Folia 3,427 ms | 같은 외부 하니스 |
| 100봇 피크 메모리 | **142.8 MB** (1.2.0) | Paper 2,586 MB, Folia 2,527 MB | 같은 외부 하니스 |
| 400봇 접속 p50 / TPS | **72 ms / 20.0** | Paper 12,556 ms / 12.8 | 같은 실행, 이전 빌드 |

위 두 행은 같은 실행의 A/B가 아니며, 같은 실행 테스트에서 Ferrite는 JVM 서버보다 CPU를 2~4× 더 씁니다.

---

## 빠른 시작 및 배포

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
cargo run -p ferrite-fetch                   # 26.3 바닐라 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

최초 실행 시 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)를
확인한 뒤 `eula=true`로 설정하고 다시 실행하세요.

**요구 사항:** Rust stable(Edition 2024), Java 25 JDK(최초 1회 `ferrite-fetch`로 바닐라 26.3 데이터를 로컬 `vanilla/`에 추출), WebView2(Windows GUI 전용, `--headless` 및 Linux 불필요).

**Docker:** 포함된 [`Dockerfile`](Dockerfile)은 `ferrite-server`(`fetch`, `convert` 하위 명령 포함)를 경량 `debian:bookworm-slim`
이미지로 빌드하며 `:25565`(게임), `:25575`(RCON), `:9100`(Prometheus `/metrics`) 포트를 노출합니다.
Linux 서버용 보안 강화 유닛 파일은 [`deploy/ferrite.service`](deploy/ferrite.service)에 있습니다.

```sh
docker build -t ferrite-mc .
docker run -d --name ferrite \
  -p 25565:25565 -p 25575:25575 -p 9100:9100 \
  -v ferrite-data:/data \
  ferrite-mc
```

<details>
<summary><b>검증, PGO 빌드, Windows 소스 실행</b></summary>

<br>

```sh
# 검증 및 PGO 릴리스 빌드
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # Windows: pwsh -File tools/pgo-release.ps1
```

```powershell
# Windows 소스 빌드 실행 (GUI는 WebView2 필요, --headless로 콘솔 전용 실행)
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

</details>

<details>
<summary><b>주요 <code>ferrite.toml</code> 설정 항목</b> — 전체 가이드는 <a href="docs/CONFIG.md">docs/CONFIG.md</a></summary>

<br>

[`ferrite.toml.example`](ferrite.toml.example)을 실행 디렉터리의 `ferrite.toml`로 복사해 사용하세요(모든 키 생략 가능):

| 키 | 기본값 | 설명 |
|---|---|---|
| `bind-address` | `"0.0.0.0:25565"` | 게임 서버 바인드 주소 |
| `online-mode` / `enforce-secure-profile` | `true` / `true` | Mojang 정품 인증 및 서명 채팅 강제 |
| `storage` / `compression` | `"fworld"` / `"auto"` | `"fworld"`(zstd/LZ4 + xxh32) 또는 `"anvil"`(`.mca`) |
| `generator` | `"rust"` | `"rust"`(순수 Rust 26.3 월드젠) 또는 `"superflat"` |
| `threads` / `lighting-pool` | `0` / `false` | 워커 스레드(`0` = 자동) 및 병렬 라이팅 풀 |
| `forwarding` | `"none"` | `"none"`, `"velocity"`, `"bungee"` 프록시 포워딩 |
| `network.send-queue-bytes` | `2097152` | 연결당 송신 큐 한도(고시야 부하 시 `16–32 MiB` 권장) |
| `network.writer-offload-bytes` | `4096` | 임계치 이상 배치의 압축·암호화 워커 오프로드 |
| `plugins.enabled` / `plugins.auto-convert-native` | `false` / `false` | 임베디드 JVM 호스트 및 `.jar` → Rust C-ABI v2 자동 변환 |

</details>

---

## 핵심 특징

| 영역 | Ferrite의 차별점 |
|---|---|
| **Folia 스타일 리전 멀티스레딩** | 활성 청크는 엔티티·유체·레드스톤·블록 업데이트를 소유하는 독립 리전에 속합니다. 각 리전은 자체 스케줄러 스레드에서 틱하며, 리전 경계를 넘는 이동·유체·레드스톤·포탈은 전역 틱 락 없이 핸드오프 프로토콜로 처리합니다. |
| **바닐라 26.3이 곧 명세** | 지형, 바이옴, 구조물 52종, 전리품 테이블, 조합법, 아이템 컴포넌트, 블록 규칙이 공식 26.3 데이터 리포트에서 구동됩니다. 월드젠은 시드 `777` 바닐라 오라클과 블록 단위로 대조 검증합니다. |
| **엔드-투-엔드 순수 Rust 엔진** | 프로토콜 777 코덱, AES/CFB8 암호화, SIMD 배치 밀도 연산 및 2D 캐시 프리워밍 월드젠, ScalableLux 스타일 병렬 라이팅(`--lighting-pool`), `.fworld` v4 증분 zstd 스토리지가 JVM 없이 단일 정적 바이너리에서 동작합니다. |
| **이중 플러그인 생태계** | 임베디드 JVM 호스트로 Paper/Spigot/Folia `.jar` 플러그인을 실행(핵심 Bukkit/Paper API 10개 클래스의 비-NMS 메서드 **100%** 커버)하거나, 호환 플러그인을 의존성 없는 Rust C-ABI v2 네이티브 `cdylib`로 자동 변환해 핫로드할 수 있습니다. |
| **운영 도구 및 데스크톱 UX 내장** | 프레임리스 **Tauri 2 Windows 앱**(실시간 대시보드, 콘솔, 안전한 설정, 5개 언어), Docker·`systemd` 배포 구성, Velocity/BungeeCord 포워딩, RCON(`25575`), Prometheus `/metrics`(`9100`), `/profile` HTML 플레임그래프를 기본 제공합니다. |

---

## 성능

모든 차트: v1.2.3은 회색, v1.2.4는 파랑, 같은 공유 호스트. 원본 데이터는 [`docs/perf/v1.2.4/metrics.json`](docs/perf/v1.2.4/metrics.json)에 있습니다.

### 시나리오별 틱 시간

<p align="center">
  <img src="docs/perf/v1.2.4/latency-tail.png" alt="13개 시나리오의 평균·p99 틱 시간, v1.2.3 대 v1.2.4: 800봇 view 10이 31.4 ms에서 19.7 ms로" width="100%">
</p>

*13개 중 12개 시나리오의 틱 시간이, 13개 모두의 p99가 줄었습니다. 400봇 Superflat 평균(+9%)은 노이즈 범위입니다.*

### 릴리스 추이

<p align="center">
  <img src="docs/perf/v1.2.4/bench-version-delta.png" alt="800봇 view 10, 1,000봇 view 2, 100봇 슈퍼플랫의 13개 릴리스 평균 틱 시간 추이" width="100%">
</p>

*800봇 view 10은 같은 호스트에서 13개 릴리스 중 가장 빠릅니다.*

### 시간이 쓰이는 곳

<p align="center">
  <img src="docs/perf/v1.2.4/bench-stages.png" alt="800봇 view 10의 리전 틱당 단계별 시간, v1.2.3 대 v1.2.4" width="100%">
</p>

*리전 틱당 절감분은 대부분 엔티티 추적, 엔티티 틱, 유체, 중력/레드스톤 단계에서 나왔고, 플레이어 단계는 5% 느려졌습니다.*

### 월드젠

<p align="center">
  <img src="docs/perf/v1.2.4/bench-worldgen.png" alt="오버월드 월드젠 스레드 스케일링과 차원별 초당 청크, v1.2.3 대 v1.2.4" width="100%">
</p>

*오버월드 처리량은 12스레드에서 27% 늘었고(1스레드 대비 5.11×), 엔드는 이번 측정에서 1.2.3보다 13% 느리며, 1,000 chunks/s 목표는 달성하지 못했습니다.*

### Paper · Folia · Pumpkin · Vanilla와 비교

<p align="center">
  <img src="docs/perf/v1.2.4/compare-join-memory.png" alt="같은 외부 하니스에서 측정한 Ferrite, Pumpkin, Vanilla, Paper, Folia의 100봇 접속 p50과 피크 메모리" width="100%">
</p>

| 서버 | 100봇 접속 p50 | 100봇 피크 RSS | Ferrite 1.2.0 대비 (같은 하니스) |
|---|---:|---:|---|
| **Ferrite 1.2.4** (저장소 하니스) | **3.72 ms** | **135.9 MiB** | 하니스가 달라 비교 불가, 아래 참고 |
| **Ferrite 1.2.0** (외부 하니스) | **45.59 ms** | **142.8 MB** | 기준 |
| Pumpkin 0.2.2 | 114 ms | 625 MB | 2.5× 느림, 메모리 4.4× |
| Vanilla 26.3 | 182 ms | 2,095 MB | 4.0× 느림, 메모리 14.7× |
| Paper 26.3 | 603 ms | 2,586 MB | 13.2× 느림, 메모리 18.1× |
| Folia 26.3 | 3,427 ms | 2,527 MB | 75.2× 느림, 메모리 17.7× |

동일 조건 비교는 마지막 열입니다. Ferrite 1.2.0은 나머지 넷과 같은 외부 하니스에서 측정했습니다.
1.2.4 행은 저장소 자체 봇 하니스(슈퍼플랫, 클라이언트와 설정이 다름) 값이므로, 외부 하니스 값을
3.72 ms로 나눈 이전 README의 배수(162×, 920×)는 격차를 과장한 것이어서 위 표로 대체했습니다.
방법 전체: [`docs/perf/2026-12-01/README.md`](docs/perf/2026-12-01/README.md).

**같은 실행에서 돌린 A/B가 아닙니다.** Pumpkin·Paper·Vanilla는 2026-11-25, Folia는 2026-11-25(접속·RSS)와
2026-12-01(부팅·SLP), Ferrite 1.2.0은 2026-12-02에 같은 12-vCPU 호스트에서 `online-mode=false`,
`view-distance=8`, 시드 0으로 각 1회 측정했습니다.

<details>
<summary><b>릴리스 매트릭스 전체</b> — 13개 봇 시나리오</summary>

<br>

| 시나리오 | 평균 | p99 | 피크 RSS |
|---|---:|---:|---:|
| 800봇 · Fixture view 10 | **19.72 ms** | **36.25 ms** | 1,321 MiB |
| 800봇 · Fixture view 6 | **12.61 ms** | **27.50 ms** | 1,401 MiB |
| 1,000봇 · Fixture view 2 | 7.49 ms | 20.81 ms | 1,445 MiB |
| 400봇 · Fixture view 6 | 8.48 ms | 17.89 ms | 640 MiB |
| 400봇 · Fixture view 10 | 15.53 ms | 29.96 ms | 669 MiB |
| 200봇 · Fixture view 16 | 10.71 ms | 20.80 ms | 496 MiB |
| 400봇 · forceload ×10 | 8.80 ms | 17.76 ms | 638 MiB |
| 800봇 · 정지 상태 | 7.37 ms | 26.34 ms | 724 MiB |
| 400봇 · 1 ms 접속 폭주 | 3.64 ms | 14.61 ms | 481 MiB |
| 400봇 · Fixture view 2 | 3.79 ms | 13.27 ms | 433 MiB |
| 100봇 · Fixture view 2 | 1.40 ms | 4.20 ms | 186 MiB |
| 400봇 · Superflat | 1.98 ms | 10.05 ms | 306 MiB |
| 100봇 · Superflat | 0.53 ms | 0.85 ms | 136 MiB |

</details>

<details>
<summary><b>마이크로벤치마크와 월드젠 참고</b></summary>

<br>

| 작업 | 기준 | v1.2.4 |
|---|---:|---:|
| 월드젠, 1 / 12스레드 | 15.5 / 81.7 cps | **26.1 / 133.4 cps** |
| 지형 전용, 64청크 | 4.37 ms/chunk | **4.27 ms/chunk**, 해시 `7f1092f91dd440a0` |
| 프리젠, 512 / 1,024 / 2,048청크 | 63.4 / 71.6 / 80.5 cps | **118.2 / 106.7 / 113.8 cps** (1.2.2) |
| `.fworld` 전체 저장, 64청크 | 56.9 ms (zlib) | **45.7 ms (zstd)** (1.2.2) |
| SLP 순차 / 파이프라인 | 8,628.6 / 10,937.0 req/s | **8,881.5 / 12,218.7 req/s** (1.2.2) |

월드젠은 12스레드에서 5.11×로 확장하고(11스레드 최고 147.8 cps), 네더 244.0 cps, 엔드 1,668.9
cps입니다. 목표였던 1,000 cps는 **달성하지 못했습니다**: 출력은 바닐라와 비트 단위로 동일하게
유지되고, 호스트는 12스레드에서 약 5×로 확장하며, 1스레드는 청크당 CPU 약 40 ms가 필요합니다.
프리젠·zstd 저장·SLP는 1.2.4에서 재측정하지 않아 1.2.2 측정값을 유지합니다(프리젠은 캐시 경로보다
1.86× / 1.49× / 1.41×, zstd 증분 flush 1.78 ms·콜드 로드 0.15 ms). 월드젠 기준값은 1.2.1,
프리젠은 1.2.2 캐시 경로, SLP는 1.2.0 값입니다.

</details>

<details>
<summary><b>측정 참고 및 주의 사항</b></summary>

<br>

- 800봇 view 10은 2회 측정했습니다: 평균 19.72–20.65 ms, p99 36.25–41.24 ms(최선 샘플 표시). 지형 해시는 동일합니다.
- 1.2.3 대비 13개 중 12개 시나리오의 평균이 개선됐고 13개 모두 p99가 낮습니다(800 view 10 평균 -37%). 예외는 400봇 Superflat 평균 `1.81 → 1.98 ms`(+9%, 50 ms 초과 틱 1회)로, 공유 호스트의 노이즈 범위이며 p99는 4% 낮습니다.
- 피크 RSS는 1,000 view 2(1,445 vs 1,132 MiB)와 800 view 6(1,401 vs 1,182 MiB)에서 높아졌습니다.
- 호스트 부하는 `4.4–9.9`(1.2.3: `4.5–17.5`)였고 대부분 단일 런이라 동일 부하 A/B가 아닙니다.
- 13개 시나리오 전체의 접속 및 RSS/CPU 차트는 [v1.2.4 리포트](docs/perf/v1.2.4/README.md)에 있습니다.

</details>

### 이전 벤치마크

[1.2.3 리포트](docs/perf/v1.2.3/README.md)가 이전 전체 매트릭스이고, [1.2.2](docs/perf/v1.2.2/README.md), [1.2.1](docs/perf/v1.2.1/README.md)과
[1.2.0](docs/perf/v1.2.0/README.md)이 이전 마이크로벤치마크의 기준입니다. 1.1.3·1.1.4는
[`docs/perf/`](docs/perf/README.md)에 보관되어 있습니다.

---

## Ferrite가 더 빠른 이유

<p align="center">
  <img src="docs/perf/v1.2.4/compare-same-run.png" alt="50~400봇의 접속 시간, 피크 메모리, TPS, 틱 시간: 한 번의 순차 실행에서 Ferrite와 Folia, Leaf, Paper, Purpur 비교" width="100%">
</p>

*모든 서버를 새로 띄워 같은 호스트, 같은 봇으로 차례로 측정한 유일한 실행입니다
([2026-11-23](docs/perf/2026-11-23/server-comparison.md), Ferrite 빌드 `5e76edd2`, 1.2.4 아님).
400봇에서 Ferrite는 20.0 TPS와 중앙값 접속 72 ms를 유지했고, Paper는 12.8 TPS와 접속 12.6초,
Folia는 400명 중 275명에서 실행이 종료됐습니다.*

### 이유별 근거

| # | 주장 | 측정값 | 이유 (코드 위치) |
|---|---|---|---|
| 1 | 부하가 늘어도 접속이 빠름 | 400봇 같은 실행: **72 ms** 대 11,107~12,556 ms (Leaf / Purpur / Paper), 154~174×. 100봇 외부 하니스: 45.59 ms 대 Paper 602.62 ms (13.2×) | JVM 워밍업이 없는 Rust 서버(JVM 쪽은 매번 콜드 스타트라 JIT 워밍업이 수치에 포함), 접속 수락 전에 레지스트리 선로딩, 상태 응답 1회 쓰기(`ferrite-net`). 어느 요소가 가장 큰지는 이 실행으로 분리되지 않습니다. |
| 2 | 모든 코어에 작업이 퍼짐 | 400봇에서 CPU **943%** (12코어 중 약 9.4코어) 대 Leaf·Paper·Purpur 446~473%. 800봇 / view 10은 669.8% | 리전은 엔티티·유체·레드스톤을 각자 소유하는 독립 단위이고, `ferrite-region` 스케줄러가 마감이 가장 빠른 리전을 놀고 있는 워커에 배정합니다(기본값은 논리 CPU당 스레드 1개). CPU 절감이 아니라 지연 시간과 맞바꾼 처리량입니다. |
| 3 | 틱이 예산 안에 머무름 | 400봇: **20.0 TPS** 대 Paper 12.8 (Leaf·Purpur도 20.0). 800봇 / view 10: 평균 19.72 ms, p99 36.25 ms | 리전별 틱이라 붐비는 구역이 전역 락을 잡지 않습니다. Paper의 하락에는 접속 폭주 구간 틱이 섞여 있으니 [2026-11-23 리포트](docs/perf/2026-11-23/server-comparison.md)의 TPS 주의사항과 함께 보세요. |
| 4 | 청크를 한 번만 인코딩해 여러 명에게 전송 | 200명: 소켓별 zlib **69.34 ms** 대 `SharedFrame` **0.36 ms**, **195.2×** | `ferrite-net/src/game.rs`의 `SharedFrame`이 프레임 바이트를 `Arc`로 공유해 N명이 압축 1회를 재사용합니다. 다른 서버와의 비교가 아니라 Ferrite 자체의 단순 경로와 비교한 마이크로벤치마크입니다. |
| 5 | 틱당 부가 작업이 캐시에 들어감 | 엔티티 트래커 리전 틱당 **8.152 → 4.789 ms** (-41.3%), 유체 -59.3%, 중력/레드스톤 -75.2% (1.2.3 → 1.2.4, 800봇 / view 10) | 캐시가 있는 뷰어 우선 트래커, 뷰어별 패킷 배치, 쌍 단위 항목 64 KiB 대신 관찰자당 128바이트 밀집 비트셋 `SeenSet`(`ferrite-server/src/game/global.rs`). 아웃바운드 큐(`Mutex` + `Notify`)는 틱을 막지 않고 클라이언트별로 상한이 있으며, 1.2.4 마이크로벤치마크에서 패킷 전송 -55%. |
| 6 | 작은 메모리 | 400봇: **981 MiB** 대 2,483~4,468 MiB (2.5~4.6×). 100봇: 142.8 MB 대 Paper 2,585.6 MB (18.1×) | `mimalloc`을 쓰는 네이티브 바이너리(`ferrite-server/src/main.rs`), 지연 로딩 레지스트리, JVM 힙 없음. JVM 서버는 `-Xms1G -Xmx4G`로 실행했으므로 수치 일부는 실제 데이터가 아니라 설정된 힙입니다. |
| 7 | 월드젠이 순수 Rust 병렬 | 12스레드 **133.4 chunks/s** (1스레드 26.1), 지형 해시 `7f1092f91dd440a0` 비트 동일 | 청크 생성이 JVM 없는 순수 Rust입니다. 확장 한계는 아래 참고. 저장소에 다른 서버의 월드젠 수치가 없어 비교하지 않습니다. |

<p align="center">
  <img src="docs/perf/v1.2.4/compare-mechanisms.png" alt="원리 근거: SharedFrame 팬아웃 195.2×, 리전 틱 단계별 절감, 월드젠 스레드 스케일링, JVM 서버와 CPU 사용량 비교" width="100%">
</p>

### Ferrite가 더 낫지 않은 부분

- **월드젠은 목표 미달입니다.** 1,000 chunks/s 목표는 달성하지 못했습니다. 12스레드 오버월드 133.4 chunks/s이고
  호스트 확장은 5.11×(효율 42.6%)에 그칩니다. 오버월드 청크당 CPU 시간은 1스레드에서 여전히 약 40 ms입니다.
- **CPU를 더 씁니다.** 같은 실행 테스트에서 Ferrite는 CPU 919~944%, JVM 서버는 222~473%였습니다.
  접속은 빠르고 TPS도 유지되지만, 코어가 적은 호스트에서는 이점이 줄어듭니다.
- **Leaf·Purpur 대비 틱 시간 우위는 주장하지 않습니다.** 이들도 400봇까지 20.0 TPS를 유지했고,
  차이는 접속과 메모리입니다. Ferrite의 `/mspt`는 JVM 프로브와 다른 양을 읽으므로 틱 시간은 JVM 서버만 표시했습니다.
- **플러그인 커버리지는 부분적입니다.** 내장 JVM 호스트는 핵심 Bukkit/Paper API 10개 클래스의 비-NMS 메서드
  100%를 커버할 뿐 전체 생태계가 아니며, NMS 플러그인은 범위 밖입니다.
- **데스크톱 앱은 Windows 전용입니다.** Linux 데스크톱 GUI는 없고 Linux에서는 `--headless`로 실행합니다.
- **비교는 A/B가 아니라 스냅샷입니다.** 경쟁 서버 수치는 2026-11-23~12-01, 부하가 최대 12.2인 공유 호스트 1대,
  지점당 1회, 이전 Ferrite 빌드(1.2.0과 `5e76edd2`) 기준이며, 링크된 리포트의 설정 외 별도 튜닝은 하지 않았습니다.
  1.2.4로 다시 측정하지 않았습니다.
- 출처: [`docs/perf/2026-12-01/README.md`](docs/perf/2026-12-01/README.md),
  [`docs/perf/2026-11-23/server-comparison.md`](docs/perf/2026-11-23/server-comparison.md),
  [`docs/perf/v1.2.4/metrics.json`](docs/perf/v1.2.4/metrics.json).

---

## 윈도우 앱

Windows에서는 `ferrite-server.exe`에 네이티브 **Tauri 2 데스크톱 창**(`1080×720` 프레임리스 셸)이
내장됩니다. 웹뷰는 11개 IPC 명령으로 Rust와 통신하고, 게임 루프는 별도 스레드와 독립 Tokio
런타임에서 실행되므로 화면 리페인트나 콘솔 종료가 틱을 막지 않습니다.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite 윈도우 앱 콘솔: 실시간 로그, 텔레메트리 칩, 필터, 명령어 독" width="100%">
</p>

<sub>화면은 실제 [`crates/ferrite-server/ui`](crates/ferrite-server/ui) 프론트엔드를 헤드리스 브라우저에서 데모 데이터로 렌더링한 이미지입니다.</sub>

<details>
<summary><b>화면별 주요 기능</b> — 콘솔, 플러그인, 플레이어, 프리젠, 대시보드, 설정, 편집기, 다국어</summary>

<br>

| 화면 | 주요 기능 |
|---|---|
| **콘솔** | 전체 창 ANSI 제거 로그 뷰어(애니메이션 프레임 배치, 최대 2,500행 제한), 플로팅 텔레메트리 바(주소·프로토콜·버전·실시간 TPS/MSPT), 레벨 필터(`ALL`/`WARN+`/`ERROR`), `Ctrl+F` 검색, 원클릭 명령(`list`, `tps`, `mspt`, `save-all`, 난이도, 시간, 날씨, `plugins`, `help`), `↑`/`↓` 히스토리. |
| **플러그인** | 실제 jar 메타데이터·아이콘, JVM/네이티브 런타임과 로드·실패 상태, JVM 호스트 핫 on/off, `config.yml` 편집, 수동 Rust 변환의 대기/실행/완료 상태. |
| **플레이어** | 체력·배고픔·XP·게임모드·차원·좌표와 41칸 인벤토리를 실시간 표시. 수정은 콘솔과 같은 명령으로 실행하며, 입력 중인 필드는 1초 갱신이 덮어쓰지 않습니다. |
| **월드 프리젠** | 시작 청크 좌표·개수·차원을 직접 지정하고 초당 청크·진행률·ETA를 표시. 생성분은 256청크마다 해당 차원의 Anvil/FWorld에 flush됩니다. |
| **실시간 대시보드** | Rust 메트릭 1 Hz 스냅샷으로 6개 KPI 카드(5초 TPS, 평균 MSPT, p95/p99 MSPT, 연결 수, RX/TX, 월드젠 속도)와 120초 히스토리 캔버스 차트 4종·누적 카운터 표시. |
| **충돌 없는 설정** | `.fworld`/Anvil 스토리지, 압축, 워커 스레드, `--lighting-pool`, `--gpu-accel`, 네트워크 파이프라인 설정을 벤토 그리드로 제공. 실행 중 위험 항목은 잠금 처리되며 저장 시 검증 후 `ferrite.toml.bak` 백업 유지. **스냅샷 백업**으로 `backups/`에 즉시 저장(최소 6개 보관). |
| **고급 편집기** | `ferrite.toml` 원문 편집(`Ctrl+S` 저장, `Tab` 공백 2칸). 실제 Rust `Config` 파서로 사전 검증 후 교체. |
| **다국어 및 셸** | UI와 서버 로그 모두 **5개 언어**(한국어·영어·일본어·중국어·스페인어) 실시간 전환(`set_log_language`), 다크/라이트 글래스 테마, 최초 실행 EULA 안내, 30초 워치독이 포함된 안전 종료. |

1.1.3부터는 콘솔이 스테이지 안에서 스크롤되어 로그가 쌓여도 명령어 독이 화면 밖으로 밀리지 않고,
웹뷰를 리로드해도 실행 중인 서버 단계와 가동 시간을 복원합니다. 대시보드 차트는 높이만 바뀌는
리사이즈에도 backing store를 맞추고, 벤치 앱은 테마·언어를 저장하고, 부분 업로드를 중복 없이
재시도하며, Alt+F4에서 자식 프로세스를 정리합니다.

</details>

<details>
<summary><b>추가 스크린샷 및 단축키</b> — 대시보드, 설정, TOML 편집기, 라이트 테마</summary>

<br>

<p align="center">
  <img src="docs/assets/ui/ui-dashboard-dark.png" alt="Ferrite 실시간 대시보드: TPS, MSPT, 네트워크, 월드젠 차트 및 누적 카운터" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-settings-dark.png" alt="Ferrite 윈도우 설정: 스토리지, 스레딩, 네트워크 파이프라인, 스냅샷 제어" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-config-dark.png" alt="Ferrite 고급 ferrite.toml 편집기 및 검증 상태 배지" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-plugins-dark.png" alt="Ferrite 윈도우 앱 플러그인: JVM/네이티브 카드, 핫 on/off, Rust 변환 상태, config.yml 편집기" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-players-dark.png" alt="Ferrite 윈도우 앱 플레이어: 실시간 체력·배고픔·XP·게임모드와 41칸 인벤토리 편집" width="100%">
</p>
<p align="center">
  <img src="docs/assets/ui/ui-world-dark.png" alt="Ferrite 윈도우 앱 월드 프리젠: 시작 청크·개수·차원, 속도·진행률·ETA" width="100%">
</p>

<p align="center">
  <img src="docs/assets/ui/ui-console-light.png" alt="Ferrite 라이트 테마 콘솔" width="100%">
</p>

| 단축키 | 동작 |
|---|---|
| `Ctrl+F` | 로그 검색창 포커스 |
| `Ctrl+L` | 콘솔 로그 비우기 |
| `Ctrl+S` | 고급 편집기에서 `ferrite.toml` 검증 후 저장 |
| `↑` / `↓` | 명령어 히스토리 탐색 |
| `Esc` | 검색 초기화 후 명령어 입력줄로 복귀 |
| `Tab` | TOML 편집기에서 공백 2칸 삽입 |

</details>

---

## 아키텍처

```mermaid
flowchart LR
  C["Minecraft 26.3 클라이언트<br/>프로토콜 777"] --> N["ferrite-net<br/>프레이밍 · CFB8 · SharedFrame · 속도 제한"]
  N --> R["ferrite-region<br/>Folia 스타일 리저나이저 + 병렬 스케줄러"]

  R --> E["ferrite-entity<br/>몹 90종 · AI · 경로탐색"]
  R --> W["ferrite-world<br/>청크 · .fworld v4 / Anvil"]
  R --> L["ferrite-light<br/>ScalableLux 스타일 풀"]
  R --> G["ferrite-worldgen<br/>SIMD 밀도 · 구조물 52종"]

  W --> D[("월드 데이터<br/>.fworld / .mca")]
  P["Paper / Spigot / Folia .jar"] --> H["ferrite-plugin-host<br/>JVM 호스트 + C-ABI v2 네이티브"]
  H --> R
  R --> O["관측성<br/>/tps · /mspt · /profile · :9100 /metrics"]
```

<details>
<summary><b>핵심 서브시스템</b> — 리전, 스토리지, 네트워크, 라이팅, 관측성</summary>

<br>

| 서브시스템 | 설계 특징 |
|---|---|
| **리전 멀티스레딩** | 활성 청크가 엔티티·유체·레드스톤·예약 틱을 소유하는 리전으로 동적 병합/분할됩니다. 리전 간 경계 작업은 전역 틱 락 없이 비동기 핸드오프 시그널(`FluidPlace`, `NeighborUpdate`, `RedstoneChange`, 포탈/텔레포트)로 전달합니다. |
| **스토리지 및 `ferrite-server convert`** | 기본 **`.fworld`(`FWRD` v4)**는 청크별 zstd 레코드와 `xxh32` 체크섬으로 원자적 증분 저장(`1.78 ms` / 4청크)과 롤링 스냅샷을 제공합니다. 표준 **Anvil(`.mca`)** 호환 및 `ferrite-server convert` CLI(`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`)를 포함합니다. |
| **네트워크 및 보안** | `SharedFrame`이 다중 수신자 패킷을 한 번만 인코딩·압축하며, `4 KiB` 이상 배치는 압축과 CFB8 암호화를 블로킹 워커로 오프로드합니다. Mojang 인증, 서명 채팅, Velocity/BungeeCord 포워딩, 토큰 버킷 스팸 제한 및 O(1) IP당 연결 제한을 지원합니다. |
| **라이팅 및 월드젠** | `--lighting-pool`은 워커 로컬 엔진으로 결정적 전체 높이 라이팅을 수행합니다. 순수 Rust 월드젠은 `Noise`/`ShiftedNoise`/`ShiftA`/`ShiftB`/`Spline`을 AVX2/SIMD 배치로 처리하고 `5×5` 셀 코너의 2D `Cached` 노드를 프리워밍합니다. |
| **관측성** | 내장 `/tps`, `/mspt`, `/profile`(대화형 HTML 플레임그래프 내보내기), `:25575` RCON, `:9100` Prometheus `/metrics` 엔드포인트를 제공합니다. |

</details>

<details>
<summary><b>이중 플러그인 생태계</b> — 임베디드 JVM 호스트 또는 네이티브 Rust C-ABI v2</summary>

<br>

| 방식 | 크레이트 | 동작 방식 | 적합한 용도 |
|---|---|---|---|
| **임베디드 JVM 호스트** | `ferrite-plugin-host`, `ferrite-jvm` | 수정 없는 Paper/Spigot/Folia `.jar` 플러그인을 프로세스 내 JVM에서 실행. 핵심 Bukkit/Paper API 10개 클래스의 비-NMS 메서드 **100%** 커버. | 대형·서드파티 `.jar` 플러그인 |
| **네이티브 Rust C-ABI v2** | `ferrite-plugin-convert`, `ferrite-dynamic-plugins` | `.jar` 바이트코드를 의존성 없는 Rust `cdylib`로 트랜스파일(C-ABI v1/v2 훅 19종). 핫로드 및 대형 플러그인 JVM 자동 폴백(`auto-convert-native`) 지원. | JVM 오버헤드 없는 고성능 확장 |

</details>

---

## 바닐라 패리티

월드젠은 공식 26.3 서버 오라클(시드 `777`, [월드젠 핸드오프](docs/handoff/2026-12-01-worldgen-complete.md))과 블록·바이옴 단위로 대조 검증하며, 구조물은 **52 / 52** 일치합니다.

<details>
<summary><b>월드젠 오라클 검증 표</b></summary>

<br>

| 영역 | 바닐라 26.3 대조 대상 | 일치율 |
|---|---|---:|
| 엔드, 106청크 | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (`821,337 / 821,337`) |
| 네더 바이옴, 225청크 | 230,400 바이옴 셀 | **100.0000%** |
| 네더 블록, 49청크 | glowstone, quartz, gold, debris, blackstone | **100.00% 재현율** |
| 얼어붙은 바다, 81청크 | snow, ice, packed/blue ice | **99.67–100%** |
| 오버월드 지표, 15청크 | 비-마을 3,840컬럼 | **99.974%** (1컬럼 차이) |
| 구조물 | 직소 + 비-직소 20종 전체 | **52 / 52** |

<sub>바닐라 자체도 청크 로드 순서에 따라 데코레이션 순서가 달라지므로 저장된 오라클은 진단 지표로 활용합니다.</sub>

</details>

<details>
<summary><b>게임플레이 및 프로토콜 777 커버리지</b> — 몹 90/90, 엔티티 161/161, 명령어 94/94</summary>

<br>

| 도메인 | 구현 범위 |
|---|---|
| **프로토콜 777 및 아이템** | Play/Configuration/Login/Status 코덱, AES/CFB8, 서명 채팅, `PlayPingRequest`/`PlayPongResponse`, `GameRuleValues`/`SetGameRule`, `DamageEvent`, 모루 `CustomName` 텍스트 컴포넌트, 26.3 아이템 컴포넌트 와이어 인코딩(`firework_explosion`, `fireworks`, `pot_decorations`, `block_state`, `suspicious_stew_effects` 등). |
| **몹 및 엔티티** | 몹 **90/90** (26.3 `Creaking` + `creaking_heart` 수명주기, `HappyGhast`, `CopperGolem`, `SulfurCube`, `Warden`, `Breeze`, `Armadillo`, `Bogged`, `EnderDragon`, `Wither` 포함), 엔티티 **161/161**, 주민 거래/가십/스케줄, 교배, 끈, 탈것, 철퇴(Mace)·돌풍(Wind Burst) 전투. |
| **월드 메커니즘** | 블록 엔티티 **49/49**, 인챈트 **43/43**, 상태 효과 **40/40**, 레드스톤, 피스톤, 호퍼, 양조, 신호기, 금고(Vault), 유체, 불, 중력, `SculkPatch` 깊은 어둠 확산, 네더·엔드 차원 포탈. |
| **전리품·조합·명령어** | 데이터 기반 26.3 전리품 테이블(확장 `location_check`, `set_item`, `set_fireworks`, `set_custom_model_data`, `set_random_dyes`), 전체 조합/대장장이/석재 절단/화로/양조, 명령어 루트 **94/94** 및 게임 규칙([`COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)). |

</details>

---

## 워크스페이스 (28개 크레이트)

<details>
<summary><b>계층별 크레이트 맵</b></summary>

<br>

| 계층 | 크레이트 | 역할 |
|---|---|---|
| **프로토콜·네트워크** | `ferrite-protocol`, `ferrite-net`, `ferrite-text` | 26.3/777 패킷 코덱, 프레이밍, CFB8 암호화, `SharedFrame`, 라이터 오프로드, 속도 제한, 텍스트 컴포넌트 |
| **리전 코어** | `ferrite-region`, `ferrite-math` | Folia 스타일 리저나이저, 병렬 리전 스케줄러, AABB/벡터/레이캐스트 수학 |
| **월드·월드젠** | `ferrite-world`, `ferrite-worldgen`, `ferrite-light`, `ferrite-nbt`, `ferrite-data`, `ferrite-fetch` | 청크, `.fworld`/Anvil IO, SIMD 밀도/바이옴/구조물, 병렬 라이팅 풀, NBT/SNBT, 바닐라 26.3 데이터 테이블·순수 Rust 추출기 |
| **게임플레이** | `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | 몹·AI, 유체, 컨테이너 메뉴, 아이템 컴포넌트·와이어 코덱, 조합법, 전리품 테이블 |
| **명령·운영** | `ferrite-command`, `ferrite-admin`, `ferrite-profiler`, `ferrite-config`, `ferrite-console` | Brigadier 디스패처, 게임 규칙, 밴/OP/화이트리스트, `/tps`/`/mspt`/플레임그래프, TOML 설정, 콘솔 |
| **플러그인** | `ferrite-plugin-host`, `ferrite-jvm`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`, `ferrite-plugin-meta` | 임베디드 JVM Paper/Spigot 호스트, JNI 브리지, C-ABI v2 네이티브 로더, `.jar` 바이트코드 변환기, 메타데이터 |
| **서버 바이너리** | `ferrite-server` | CLI 및 Windows Tauri 2 데스크톱 앱, 월드 루프 배선, RCON, Prometheus `/metrics`, `fetch` / `convert` / `plugin-convert` 하위 명령 |

</details>

---

## 현재 상태 및 문서

| 상태 | 내용 |
|---|---|
| ✅ **자동 검증 완료** | 프로토콜 26.3/777, 암호화, 서명 채팅, Velocity/Bungee, 리전 멀티스레딩, `.fworld`/Anvil IO, 병렬 라이팅, 전 차원 순수 Rust 월드젠(구조물 52/52), 몹 90/90, 엔티티 161/161, 블록 엔티티 49/49, 인챈트 43/43, 상태 효과 40/40, 레드스톤/피스톤/호퍼/양조/신호기, 네더·엔드 보스전, 명령어 루트 94/94, 비-NMS Paper/Bukkit API 커버리지, Ubuntu/Windows PGO 릴리스. |
| ⛔ **수동 확인 대기** | 실제 Minecraft 26.3 클라이언트 화면/UI 검증([`docs/manual-checklist.md`](docs/manual-checklist.md)) 및 물리 Windows 데스크톱 Tauri 2 창 확인. |

<details>
<summary><b>문서 및 벤치마크 아카이브 색인</b></summary>

<br>

| 문서 | 내용 |
|---|---|
| [`docs/README.md`](docs/README.md) | 전체 문서 색인 |
| [`docs/CONFIG.md`](docs/CONFIG.md) · [`docs/CONFIG-PAPER.md`](docs/CONFIG-PAPER.md) | `ferrite.toml` 및 Paper/Bukkit 설정 레퍼런스 |
| [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md) | 94개 명령어 루트 구현 현황 |
| [`docs/OPTIMIZATIONS.md`](docs/OPTIMIZATIONS.md) | 성능 최적화 및 핫패스 개선 이력 |
| [`docs/perf/v1.2.4/README.md`](docs/perf/v1.2.4/README.md) | `v1.2.4` 전체 매트릭스: 13개 봇 시나리오, 틱 단계, 접속/RSS/CPU, 월드젠 스케일링, 지형 해시 및 1.2.3 대비 델타(저장·SLP·프리젠은 이월) |
| [`docs/perf/v1.2.3/README.md`](docs/perf/v1.2.3/README.md) | `v1.2.3` 전체 매트릭스: 13개 봇 시나리오, 7개 차트, 틱 단계, 접속/RSS/CPU, 월드젠, 지형 해시 및 1.2.2 대비 델타(아카이브) |
| [`docs/perf/v1.2.2/README.md`](docs/perf/v1.2.2/README.md) | `v1.2.2` 전체 매트릭스: 13개 봇 시나리오, 8개 차트, 틱 단계, 접속/RSS/CPU, 월드젠, 프리젠, 스토리지, SLP (아카이브) |
| [`docs/perf/v1.2.1/README.md`](docs/perf/v1.2.1/README.md) | `v1.2.1` 릴리스 매트릭스 (아카이브): 13개 봇 시나리오, 월드젠 A/B, p99.9/피크 RSS/CPU 및 1.2.0 대비 델타 |
| [`docs/perf/v1.2.0/README.md`](docs/perf/v1.2.0/README.md) | `v1.2.0` 전체 매트릭스: 13개 봇 시나리오, 틱 단계별 시간, 월드젠, SLP, 스토리지 및 1.1.4 대비 델타 |
| [`docs/perf/v1.1.4/README.md`](docs/perf/v1.1.4/README.md) | `v1.1.4` 릴리스 매트릭스 (아카이브): 13개 봇 시나리오, 틱 단계별 시간, 월드젠, SLP, 스토리지 및 1.1.3 대비 델타 |
| [`docs/perf/v1.1.3/README.md`](docs/perf/v1.1.3/README.md) | `v1.1.3` 릴리스 매트릭스 (아카이브): 13개 봇 시나리오, 틱 단계별 시간, 월드젠, SLP, 스토리지 및 델타 |
| [`docs/perf/v1.1.1/README.md`](docs/perf/v1.1.1/README.md) | `v1.1.1` 릴리스 매트릭스: 13개 봇 시나리오, 틱 단계별 시간, 월드젠, SLP 및 스토리지 |
| [`docs/perf/v1.1.0/README.md`](docs/perf/v1.1.0/README.md) | `v1.1.0` 릴리스 매트릭스: 100–1,000봇, 수신 처리량, 월드젠 및 SLP (이전) |
| [`docs/perf/v1.0.9/README.md`](docs/perf/v1.0.9/README.md) · [`v1.0.9-extreme`](docs/perf/v1.0.9-extreme/README.md) | `v1.0.9` 벤치마크, 5개 버전 성능 추이 및 1,000봇 극한 부하 아카이브. |
| [`docs/perf/v1.0.6/README.md`](docs/perf/v1.0.6/README.md) · [`v1.0.6-extreme`](docs/perf/v1.0.6-extreme/README.md) | `v1.0.6` 벤치마크 및 극한 부하 아카이브. |
| [`docs/perf/2026-12-07/README.md`](docs/perf/2026-12-07/README.md) | 로케이터 바 샤딩 A/B (400/800봇, 교차 실행, 원시 로그) |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | 미완료 과제 및 마일스톤 기록 |

</details>

---

## 법적 고지

Ferrite는 Mojang의 코드나 에셋을 배포하지 않습니다. 바닐라 데이터는 공식 서버 jar에서 로컬
`vanilla/` 디렉터리(gitignore 처리)로 추출해 사용합니다. Minecraft는 Mojang Studios의 상표이며,
Ferrite는 Mojang 또는 Microsoft와 제휴하지 않은 비공식 프로젝트입니다.

**GPL-3.0-or-later** 라이선스로 배포됩니다([`LICENSE`](LICENSE)). 서드파티 고지는 [`NOTICE.md`](NOTICE.md)를 참고하세요.
