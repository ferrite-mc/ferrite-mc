<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — Rust로 작성한 Minecraft Java 26.3 서버">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.1.1-e11d48?style=flat-square" alt="v1.1.1"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Edition%202024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust Edition 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20Proto%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, 프로토콜 777"></a>
  <a href="#워크스페이스-28개-크레이트"><img src="https://img.shields.io/badge/workspace-28%20crates-3f3f46?style=flat-square" alt="28개 워크스페이스 크레이트"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows 데스크톱 앱"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#핵심-특징">핵심 특징</a> ·
  <a href="#성능">성능</a> ·
  <a href="#윈도우-앱">윈도우 앱</a> ·
  <a href="#아키텍처">아키텍처</a> ·
  <a href="#바닐라-패리티">바닐라 패리티</a> ·
  <a href="#빠른-시작-및-배포">빠른 시작</a> ·
  <a href="#워크스페이스-28개-크레이트">크레이트</a> ·
  <a href="docs/README.md">문서</a> ·
  <a href="README.md">English</a>
</p>

</div>

> [!NOTE]
> **Ferrite**는 순수 Rust로 처음부터 작성한 비공식 **Minecraft Java 26.3 (프로토콜 777)** 서버입니다.
> 월드를 독립된 리전으로 나누어 Folia 방식으로 병렬 틱하면서, 공식 26.3 서버 jar에서 추출한 데이터
> 리포트를 기반으로 바닐라 동작을 그대로 재현합니다.

<div align="center">

| 틱 속도 (400 / 800봇) | 월드젠 (12스레드) | 바닐라 26.3 커버리지 | 리소스 (vs Paper / Folia) |
| :---: | :---: | :---: | :---: |
| **`4.60 ms`** (400) · **`7.88 ms`** (800) | **`77.8 ch/s`** 오버월드 | 몹 **`90/90`** · 엔티티 **`161/161`** | **`69 ms`** 부트 (**193×** 빠름) |
| `11.76 ms` @ 400·v6 · **`11.10k/s`** SLP | 네더 **`187.5`** · 엔드 **`1,361`** | 구조물 **`52/52`** · 명령어 **`94/94`** | **`44 MB`** 유휴 (**50×** 절감) |

</div>

---

## 핵심 특징

| 영역 | Ferrite의 차별점 |
|---|---|
| **Folia 스타일 리전 멀티스레딩** | 활성 청크는 엔티티·유체·레드스톤·블록 업데이트를 소유하는 독립 리전에 속합니다. 각 리전은 자체 스케줄러 스레드에서 틱하며, 리전 경계를 넘는 이동·유체·레드스톤·포탈은 전역 틱 락 없이 핸드오프 프로토콜로 처리합니다. |
| **바닐라 26.3이 곧 명세** | 지형, 바이옴, 구조물 52종, 전리품 테이블, 조합법, 아이템 컴포넌트, 블록 규칙이 공식 26.3 데이터 리포트에서 구동됩니다. 월드젠은 시드 `777` 바닐라 오라클과 블록 단위로 대조 검증합니다. |
| **엔드-투-엔드 순수 Rust 엔진** | 프로토콜 777 코덱, AES/CFB8 암호화, SIMD 배치 밀도 연산 및 2D 캐시 프리워밍 월드젠, ScalableLux 스타일 병렬 라이팅(`--lighting-pool`), `.fworld` v3 증분 LZ4 스토리지가 JVM 없이 단일 정적 바이너리에서 동작합니다. |
| **이중 플러그인 생태계** | 임베디드 JVM 호스트로 Paper/Spigot/Folia `.jar` 플러그인을 실행(핵심 Bukkit/Paper API 10개 클래스의 비-NMS 메서드 **100%** 커버)하거나, 호환 플러그인을 의존성 없는 Rust C-ABI v2 네이티브 `cdylib`로 자동 변환해 핫로드할 수 있습니다. |
| **운영 도구 및 데스크톱 UX 내장** | 프레임리스 **Tauri 2 Windows 앱**(실시간 대시보드, 콘솔, 안전한 설정, 5개 언어), Docker·`systemd` 배포 구성, Velocity/BungeeCord 포워딩, RCON(`25575`), Prometheus `/metrics`(`9100`), `/profile` HTML 플레임그래프를 기본 제공합니다. |

---

## 성능

### Paper · Folia · Pumpkin · Vanilla 26.3 비교

<p align="center">
  <img src="docs/perf/v1.0.9/bench-servers.png" alt="Ferrite vs Paper 26.3, Folia 26.3, Pumpkin 0.2.2, Vanilla 26.3 콜드 부트·유휴 메모리·100봇 접속 지연·100봇 피크 메모리 비교" width="100%">
</p>

| 지표 | **Ferrite** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 | **Ferrite vs Paper / Folia** |
|---|---:|---:|---:|---:|---:|---:|
| 콜드 부트 → 준비 완료 | **`69 ms`** | 13,331 ms | 11,646 ms | 146 ms | 9,106 ms | **193× / 169× 빠름** |
| 유휴 `VmRSS` | **`44 MB`** | 2,210 MB | 2,255 MB | 66 MB | 1,736 MB | **50× / 51× 메모리 절감** |
| 100봇 접속 `p50` | **`45.6 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms | **13× / 75× 빠름** |
| 100봇 피크 `VmRSS` | **`143 MB`** | 2,586 MB | 2,527 MB | 625 MB | 2,095 MB | **18× / 18× 메모리 절감** |
| 상태 리스너, `c=64` (1프로세스) | **`6,493 req/s`** | 4,917 | 5,531 | 6,241 | 5,131 | **+32% / +17%** |

> [!NOTE]
> 5종 서버 비교는 외부 하니스로 측정한 **2026-12-01** 스냅샷이며, Ferrite 열도 당시 빌드의 수치입니다
> (당시 20봇 접속에서는 Pumpkin이 `28.6 ms` 대 `53.1 ms`로 앞섰습니다). 이후 `v1.0.1`까지 접속 경로와
> 핫패스를 추가로 최적화했고, 아래 `v1.1.1` 측정에서 100봇 `3.71 ms p50`, 400봇 superflat
> `4.08 ms p50`을 기록했습니다.
> [전체 5종 비교 표 및 측정 방법](docs/perf/2026-12-01/README.md).

### `v1.1.1` 벤치마크 개요

**`v1.1.1`** (2026-12-08), 동일한 공유 12-vCPU Xeon 8358(`--release`, `lto = "fat"`) 환경에서
측정했습니다. 원시 로그, 13개 시나리오와 방법은 [**v1.1.1 벤치마크 리포트**](docs/perf/v1.1.1/README.md)에 있습니다.

| 시나리오 | 평균 / `p99` | 피크 RSS | 수신 |
|---|---:|---:|---:|
| 100봇 · Superflat | **`0.550 / 0.853 ms`** | **`129.8 MiB`** | **`2.18 MiB/s`** |
| 400봇 · Superflat | **`2.173 / 12.571 ms`** | **`338.4 MiB`** | **`32.80 MiB/s`** |
| 400봇 · Fixture view 6 | **`11.760 / 33.412 ms`** | **`653.8 MiB`** | **`50.68 MiB/s`** |
| 800봇 · Fixture view 6 | **`17.250 / 37.154 ms`** | **`1,022.7 MiB`** | **`78.25 MiB/s`** |
| 800봇 · Fixture view 10 | **`32.389 / 60.508 ms`** | **`1,176.6 MiB`** | **`75.05 MiB/s`** |
| 1,000봇 · Fixture view 2 | **`9.818 / 35.068 ms`** | **`1,088.8 MiB`** | **`65.08 MiB/s`** |

월드젠 **`77.8 ch/s`**(12스레드, 4스레드 `53.1`), 네더 `187.5`, 엔드 `1,361.4`;
상태 리스너 **`11,098.0 req/s`** 파이프라인(`8,420.2` 순차). 호스트가 공유되었고(load `4.4 → 16.9`)
동일 부하 A/B가 아니므로 속도 개선이 아니라 측정값으로 기록합니다. 100봇 superflat 평균은
`6.8%` 낮아졌지만 400봇 superflat 평균은 `18.4%` 높아졌고 1,000봇 `p99`는 `20.0%` 높아졌습니다.
패치의 노이즈 배치·캐시 변경은 매트릭스 수준의 일관된 속도 개선을 만들지 못했습니다.

### 이전 릴리스: `v1.0.9` 벤치마크 개요

비교용으로 남깁니다. **`v1.0.9`** (2026-12-07), 동일 호스트(`--release`, `lto = "fat"`)에서
측정했으며 원시 로그·`metrics.json`·방법은
[**v1.0.9 벤치마크 리포트**](docs/perf/v1.0.9/README.md)에 있습니다.

<p align="center">
  <img src="docs/perf/v1.0.9/bench-overview.png" alt="Ferrite v1.0.9 벤치마크 개요: 800봇 view 10 32.30 ms, 800봇 view 6 p99 32.79 ms, 1,000봇 1,169 MiB RAM, 월드젠 85.9 chunks/s" width="100%">
</p>

- **고시야 스트리밍 비용 약 30% 감소**: 800봇 view 10이 `46.43` → **`32.30 ms`** (`p99 61.50 ms`, **▼ `-30.4%` / `-24.1%`**), 400봇 view 10 **`23.52 ms`** (**▼ `-30.7%`**), 200봇 view 16 **`17.25 ms`** (**▼ `-31.6%`**). v1.0.9 스트리머는 뷰어당 약 1,200개의 프리페치 청크를 매 틱 조회하는 대신 스파이럴 큐의 제한된 윈도만 검사합니다. view 2/6은 그대로(`800봇 view 6` `16.34 ms`)입니다.
- **400봇 꼬리 지연 개선**: superflat `p99 10.34 → 9.45 ms` (▼ `-8.6%`), fixture `18.82 → 15.60 ms` (▼ `-17.1%`). 평균은 `+5.3%` / `+8.7%`, RSS는 `+42` / `+97 MiB`.
- **1,000봇 `9.04 ms` / `p99 27.93 ms`**: 1,000/1,000 주행 완주. 피크 RSS는 **`1,169 MiB`**로 v1.0.6보다 `+246 MiB`이며, 로케이터가 수신자별 4개 페어 맵을 유지하기 때문입니다.
- **600봇 회귀**: `5.66 → 6.83 ms` (`p99 19.86 → 25.39 ms`), 재측정 `6.95 / 24.69 ms`. 측정값 그대로 기록하며 숨기지 않습니다.
- **월드젠·스토리지**: 12스레드 오버월드 **`85.9 ch/s`**(재측정 `81.1`), 네더 `191.6`, 엔드 `1,433.9`; Anvil 4-리전 병렬 LZ4 **`64.99 ms`**(v1.0.6의 `34.12`는 재현되지 않았고 두 번의 실행이 `64.98`/`65.00`), `.fworld` v3 LZ4 전체 저장 **`55.60 ms`**, `SharedFrame` **`190–199×`** (`0.35–0.36 ms`).

### 버전별 성능 향상폭 (`v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9`, 과거 기록)

<p align="center">
  <img src="docs/perf/v1.0.9/bench-version-delta.png" alt="Ferrite 5개 버전 성능 추이 v0.5.0 → v1.0.9: MSPT 및 처리량 개선" width="100%">
</p>

| 지표 | `v0.5.0` | `v1.0.0` | `v1.0.5` | `v1.0.6` | **`v1.0.9`** | 누적 변화 (`v0.5.0 → v1.0.9`) |
|---|---:|---:|---:|---:|---:|---:|
| **800봇 극한 · view 10** 평균 / `p99` | `58.50 / 105.59 ms` | `51.84 / 97.69 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **▼ `-44.8%` / `-41.8%`** |
| **800봇 극한 · view 6** 평균 / `p99` | `22.15 / 57.39 ms` | `22.19 / 51.69 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | **▼ `-26.2%` / `-42.9%`** |
| **400봇 극한 · view 10** 평균 / `p99` | `38.48 / 76.29 ms` | `38.83 / 74.12 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **▼ `-38.9%` / `-41.0%`** |
| **400봇 극한 · view 6** 평균 / `p99` | `14.21 / 42.18 ms` | `14.54 / 45.28 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | **▼ `-20.1%` / `-24.5%`** |
| **600봇 극한 · view 2** 평균 / `p99` | `7.60 / 26.82 ms` | `6.95 / 24.49 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | **▼ `-10.1%` / `-5.3%`** |
| **1,000봇 극한 · view 2** 평균 / RSS | `9.48 ms / 1,073 MiB` | `10.63 ms / 1,039 MiB` | `8.67 ms / 996 MiB` | `8.71 ms / 923 MiB` | **`9.04 ms / 1,169 MiB`** | **▼ `-4.7%`** / RSS `+96 MiB` |
| **100봇 superflat** 평균 / `p99` | `0.69 / 1.72 ms` | `0.66 / 1.65 ms` | `0.63 / 1.29 ms` | `0.51 / 0.76 ms` | **`0.602 / 1.147 ms`** | **▼ `-12.8%` / `-33.3%`** |
| **Anvil 4-리전 병렬 (LZ4)** | `55.60 ms` | `54.82 ms` | `40.83 ms` | `34.12 ms` | **`64.99 ms`** | **▲ `+16.9%`** |

<p align="center">
  <img src="docs/perf/v1.0.9/bench-bots.png" alt="Ferrite v1.0.9 봇 동시 접속: 100/400봇의 평균·p99 MSPT와 접속 지연" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9/bench-worldgen.png" alt="Ferrite v1.0.9 순수 Rust 월드젠 12스레드 확장성 및 차원별 처리량" width="100%">
</p>

<details>
<summary><b>v1.0.9 전체 벤치마크 표</b> — 봇 동시성, 스토리지, 네트워크 팬아웃, 마이크로벤치마크</summary>

<br>

| 부하 | 월드 | 접속 `p50` / `p99` | 평균 MSPT | MSPT `p99` | 피크 RSS |
|---|---|---:|---:|---:|---:|
| 100봇 | superflat | `3.69 / 6.70 ms` | **`0.602 ms`** | **`1.147 ms`** | **`132.4 MiB`** |
| 100봇 | fixture | `3.92 / 6.89 ms` | **`1.873 ms`** | **`9.834 ms`** | **`207.8 MiB`** |
| 400봇 | superflat | `3.96 / 53.87 ms` | **`2.064 ms`** | **`9.446 ms`** | **`330.3 MiB`** |
| 400봇 | fixture | `4.22 / 50.56 ms` | **`4.924 ms`** | **`15.597 ms`** | **`514.5 MiB`** |

| 서브시스템 / 마이크로벤치마크 | `v1.0.9` 결과 |
|---|---:|
| `.fworld` v3 LZ4 전체 저장 / 증분(4청크) / 콜드 로드 | **`55.60 ms`** / `1.32 ms` / `0.20 ms` |
| `.fworld` v3 Zlib 전체 저장 / 증분(4청크) / 콜드 로드 | `47.42 ms` / `2.31 ms` / **`0.24 ms`** |
| Anvil 4-리전 병렬 LZ4 / Zlib (64청크) | **`64.99 ms`** / `62.93 ms` |
| 200명 청크 팬아웃 (`SharedFrame`) | `68.67–69.73 ms` → **`0.35–0.36 ms`** (**`190–199×`**) |
| 상태 리스너, 순차 / 파이프라인 | `7,930.2` / `10,917.8 req/s` |

<sub>스토리지 값은 2회 실행 중앙값이며, `.fworld` Zlib 전체 저장은 두 실행 간 최대 50% 차이가 납니다. 전체 리포트: [v1.0.9 리포트](docs/perf/v1.0.9/README.md) · 이전 릴리스: [v1.0.6](docs/perf/v1.0.6/README.md) · [v1.0.5](docs/perf/v1.0.5/README.md) · [v1.0.4](docs/perf/v1.0.4/README.md) · [v1.0.1](docs/perf/v1.0.1/README.md) · [v1.0.0](docs/perf/v1.0.0/README.md) · [v0.5.0](docs/perf/2026-12-06/README.md).</sub>

</details>

### 극한 부하 (`v1.0.9`, 과거 기록)

**1,000봇 주행**, 서버 시야 거리 `2–16`(`BOTS_SERVER_VIEW`), 1 ms 간격 **800봇 접속 폭주**까지
측정했습니다. 전체 15개 시나리오와 원시 로그:
[**v1.0.9 극한 부하 리포트**](docs/perf/v1.0.9-extreme/README.md).

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-scaling.png" alt="Ferrite v1.0.9 극한 부하: view 2에서 100~1,000봇 주행 확장성" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-views.png" alt="Ferrite v1.0.9 시야 거리 부하(view 2~16) 및 send-queue-bytes 느린 클라이언트 보호 정책" width="100%">
</p>

<p align="center">
  <img src="docs/perf/v1.0.9-extreme/extreme-joins.png" alt="Ferrite v1.0.9 800/1,000봇 접속 폭주 및 유휴 기준선" width="100%">
</p>

> [!TIP]
> **고시야 거리 튜닝:** `view 6` 800봇 환경에서 `network.send-queue-bytes`를 `16–32 MiB`로 올리면
> 800/800 전원이 **`16.34 ms`** 평균 MSPT(`p99 32.79 ms`)로 주행하며, **`800봇 · view 10`**도
> **`32.30 ms`**(50 ms 미만 / 20 TPS)로 동작합니다. `view 10` 400봇은 **`23.52 ms`**이며, view 6
> 800봇에서 기본 2 MiB 예산은 `p99`를 낮게 유지하는 대신 느린 클라이언트를 의도적으로
> 연결 해제합니다(163/800 생존).

<details>
<summary><b>극한 부하 실행 표 (<code>v0.5.0 → v1.0.0 → v1.0.5 → v1.0.6 → v1.0.9</code>)</b> — 1,000봇, view 6–16, 접속 폭주, 유휴</summary>

<br>

| 시나리오 | `v0.5.0` 평균 | `v1.0.0` 평균 | `v1.0.5` 평균 / `p99` | `v1.0.6` 평균 / `p99` | **`v1.0.9` 평균 / `p99`** | 누적 (`v0.5.0 → v1.0.9`) | 피크 RSS | 결과 |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| **600봇 · view 2** | `7.60 ms` | `6.95 ms` | `6.28 / 21.67 ms` | `5.66 / 19.86 ms` | **`6.83 / 25.39 ms`** | **▼ `-10.1%`** | **`612 MiB`** | 600/600 주행 |
| **800봇 · view 2** | `9.29 ms` | `7.71 ms` | `7.39 / 22.84 ms` | `7.67 / 26.78 ms` | **`7.44 / 25.10 ms`** | **▼ `-19.8%`** | **`1055 MiB`** | 800/800 주행 |
| **1,000봇 · view 2** | `9.48 ms` | `10.63 ms` | `8.67 / 27.00 ms` | `8.71 / 28.78 ms` | **`9.04 / 27.93 ms`** | **▼ `-4.6%`** | **`1169 MiB`** | 1000/1000 주행 |
| **800봇 · view 10** | `58.50 ms` | `51.84 ms` | `47.62 / 79.24 ms` | `46.43 / 81.02 ms` | **`32.30 / 61.50 ms`** | **▼ `-44.8%`** | **`1165 MiB`** | 800/800 주행 |
| **400봇 · view 10** | `38.48 ms` | `38.83 ms` | `35.13 / 63.19 ms` | `33.93 / 64.20 ms` | **`23.52 / 45.01 ms`** | **▼ `-38.9%`** | **`717 MiB`** | 400/400 주행 |
| **200봇 · view 16** | `27.66 ms` | `25.36 ms` | `25.22 / 46.73 ms` | `25.23 / 44.70 ms` | **`17.25 / 37.68 ms`** | **▼ `-37.6%`** | **`534 MiB`** | 200/200 주행 |
| **400봇 · view 6 · 16 MiB** | `14.21 ms` | `14.54 ms` | `11.35 / 32.28 ms` | `11.21 / 32.62 ms` | **`11.36 / 31.84 ms`** | **▼ `-20.0%`** | **`630 MiB`** | 400/400 주행 |
| **800봇 · view 6 · 16 MiB** | `22.15 ms` | `22.19 ms` | `16.87 / 40.60 ms` | `16.31 / 36.54 ms` | **`16.34 / 32.79 ms`** | **▼ `-26.2%`** | **`1003 MiB`** | 800/800 주행 |
| **800봇 · 1 ms 접속 폭주** | `8.37 ms` | `8.82 ms` | `7.36 / 28.15 ms` | `7.65 / 26.95 ms` | **`8.28 / 28.29 ms`** | **▼ `-1.1%`** | **`851 MiB`** | 800/800 주행 |
| **800봇 · 유휴** | `4.95 ms` | `4.49 ms` | `3.43 / 17.79 ms` | `3.68 / 18.70 ms` | **`3.94 / 17.32 ms`** | **▼ `-20.4%`** | **`433 MiB`** | 800/800 주행 |

<sub>봇이 서버와 같은 프로세스(동일 12 vCPU)에서 실행되므로 CPU와 RSS에 클라이언트 비용이 포함됩니다. 각 실행은 마지막 접속 후 30초 주행을 측정했습니다.</sub>

</details>

### 대규모 로케이터 바 (`2026-12-07`)

`bd3443d8`에서 로케이터 바의 `O(players²)` 동기화를 코디네이터 임계 경로에서 분리했습니다.
페어 상태를 수신자별 샤드로 나눠 512명 미만은 병렬 동기화하고, 뷰어별로 프레임을 배치하며,
256~512명 서버는 바를 10 Hz로 샘플링합니다. 400봇 superflat 페어 실행에서 틱 `p99`가
`11.79` → `9.06 ms`, 로케이터 CPU 점유율이 `21.4%` → `14.2%`로 줄었고 평균 MSPT는 그대로,
RSS는 약 `47 MiB` 늘었습니다(후속 과제: 상주 샤드 풀). 800봇은 실행 간 편차 안입니다.
방법·원시 로그·한계: [**2026-12-07 로케이터 A/B 리포트**](docs/perf/2026-12-07/README.md).

---

## 윈도우 앱

Windows에서는 `ferrite-server.exe`에 네이티브 **Tauri 2 데스크톱 창**(`1080×720` 프레임리스 셸)이
내장됩니다. 웹뷰는 11개 IPC 명령으로 Rust와 통신하고, 게임 루프는 별도 스레드와 독립 Tokio
런타임에서 실행되므로 화면 리페인트나 콘솔 종료가 틱을 막지 않습니다.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite 윈도우 앱 콘솔: 실시간 로그, 텔레메트리 칩, 필터, 명령어 독" width="100%">
</p>

<sub>화면은 실제 [`crates/ferrite-server/ui`](crates/ferrite-server/ui) 프론트엔드를 헤드리스 브라우저에서 데모 데이터로 렌더링한 이미지입니다.</sub>

| 화면 | 주요 기능 |
|---|---|
| **콘솔** | 전체 창 ANSI 제거 로그 뷰어(애니메이션 프레임 배치, 최대 2,500행 제한), 플로팅 텔레메트리 바(주소·프로토콜·버전·실시간 TPS/MSPT), 레벨 필터(`ALL`/`WARN+`/`ERROR`), `Ctrl+F` 검색, 원클릭 명령(`list`, `tps`, `save-all`, `plugins`, `help`), `↑`/`↓` 히스토리. |
| **실시간 대시보드** | Rust 메트릭 1 Hz 스냅샷으로 6개 KPI 카드(5초 TPS, 평균 MSPT, p95/p99 MSPT, 연결 수, RX/TX, 월드젠 속도)와 120초 히스토리 캔버스 차트 4종·누적 카운터 표시. |
| **충돌 없는 설정** | `.fworld`/Anvil 스토리지, 압축, 워커 스레드, `--lighting-pool`, `--gpu-accel`, 네트워크 파이프라인 설정을 벤토 그리드로 제공. 실행 중 위험 항목은 잠금 처리되며 저장 시 검증 후 `ferrite.toml.bak` 백업 유지. **스냅샷 백업**으로 `backups/`에 즉시 저장(최소 6개 보관). |
| **고급 편집기** | `ferrite.toml` 원문 편집(`Ctrl+S` 저장, `Tab` 공백 2칸). 실제 Rust `Config` 파서로 사전 검증 후 교체. |
| **다국어 및 셸** | UI와 서버 로그 모두 **5개 언어**(한국어·영어·일본어·중국어·스페인어) 실시간 전환(`set_log_language`), 다크/라이트 글래스 테마, 최초 실행 EULA 안내, 30초 워치독이 포함된 안전 종료. |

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

```powershell
# Windows 소스 빌드 실행 (GUI는 WebView2 필요, --headless로 콘솔 전용 실행)
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

---

## 아키텍처

```mermaid
flowchart LR
  C["Minecraft 26.3 클라이언트<br/>프로토콜 777"] --> N["ferrite-net<br/>프레이밍 · CFB8 · SharedFrame · 속도 제한"]
  N --> R["ferrite-region<br/>Folia 스타일 리저나이저 + 병렬 스케줄러"]

  R --> E["ferrite-entity<br/>몹 90종 · AI · 경로탐색"]
  R --> W["ferrite-world<br/>청크 · .fworld v3 / Anvil"]
  R --> L["ferrite-light<br/>ScalableLux 스타일 풀"]
  R --> G["ferrite-worldgen<br/>SIMD 밀도 · 구조물 52종"]

  W --> D[("월드 데이터<br/>.fworld / .mca")]
  P["Paper / Spigot / Folia .jar"] --> H["ferrite-plugin-host<br/>JVM 호스트 + C-ABI v2 네이티브"]
  H --> R
  R --> O["관측성<br/>/tps · /mspt · /profile · :9100 /metrics"]
```

### 핵심 서브시스템

| 서브시스템 | 설계 특징 |
|---|---|
| **리전 멀티스레딩** | 활성 청크가 엔티티·유체·레드스톤·예약 틱을 소유하는 리전으로 동적 병합/분할됩니다. 리전 간 경계 작업은 전역 틱 락 없이 비동기 핸드오프 시그널(`FluidPlace`, `NeighborUpdate`, `RedstoneChange`, 포탈/텔레포트)로 전달합니다. |
| **스토리지 및 `ferrite-convert`** | 기본 **`.fworld`(`FWRD` v3)**는 청크별 LZ4 레코드와 `xxh32` 체크섬으로 원자적 증분 저장(`1.28 ms` / 4청크)과 롤링 스냅샷을 제공합니다. 표준 **Anvil(`.mca`)** 호환 및 `ferrite-convert` CLI(`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`)를 포함합니다. |
| **네트워크 및 보안** | `SharedFrame`이 다중 수신자 패킷을 한 번만 인코딩·압축하며, `4 KiB` 이상 배치는 압축과 CFB8 암호화를 블로킹 워커로 오프로드합니다. Mojang 인증, 서명 채팅, Velocity/BungeeCord 포워딩, 토큰 버킷 스팸 제한 및 O(1) IP당 연결 제한을 지원합니다. |
| **라이팅 및 월드젠** | `--lighting-pool`은 워커 로컬 엔진으로 결정적 전체 높이 라이팅을 수행합니다. 순수 Rust 월드젠은 `Noise`/`ShiftedNoise`/`ShiftA`/`ShiftB`/`Spline`을 AVX2/SIMD 배치로 처리하고 `5×5` 셀 코너의 2D `Cached` 노드를 프리워밍합니다. |
| **관측성** | 내장 `/tps`, `/mspt`, `/profile`(대화형 HTML 플레임그래프 내보내기), `:25575` RCON, `:9100` Prometheus `/metrics` 엔드포인트를 제공합니다. |

### 이중 플러그인 생태계

| 방식 | 크레이트 | 동작 방식 | 적합한 용도 |
|---|---|---|---|
| **임베디드 JVM 호스트** | `ferrite-plugin-host`, `ferrite-jvm` | 수정 없는 Paper/Spigot/Folia `.jar` 플러그인을 프로세스 내 JVM에서 실행. 핵심 Bukkit/Paper API 10개 클래스의 비-NMS 메서드 **100%** 커버. | 대형·서드파티 `.jar` 플러그인 |
| **네이티브 Rust C-ABI v2** | `ferrite-plugin-convert`, `ferrite-dynamic-plugins` | `.jar` 바이트코드를 의존성 없는 Rust `cdylib`로 트랜스파일(C-ABI v1/v2 훅 19종). 핫로드 및 대형 플러그인 JVM 자동 폴백(`auto-convert-native`) 지원. | JVM 오버헤드 없는 고성능 확장 |

---

## 바닐라 패리티

### 월드젠 오라클 검증 (시드 `777`, 바닐라 26.3)

공식 26.3 서버 오라클과 블록·바이옴 단위로 대조한 결과입니다
([월드젠 핸드오프](docs/handoff/2026-12-01-worldgen-complete.md)):

| 영역 | 바닐라 26.3 대조 대상 | 일치율 |
|---|---|---:|
| 엔드, 106청크 | `end_stone`, `obsidian`, `iron_bars`, `bedrock` | **100.0000%** (`821,337 / 821,337`) |
| 네더 바이옴, 225청크 | 230,400 바이옴 셀 | **100.0000%** |
| 네더 블록, 49청크 | glowstone, quartz, gold, debris, blackstone | **100.00% 재현율** |
| 얼어붙은 바다, 81청크 | snow, ice, packed/blue ice | **99.67–100%** |
| 오버월드 지표, 15청크 | 비-마을 3,840컬럼 | **99.974%** (1컬럼 차이) |
| 구조물 | 직소 + 비-직소 20종 전체 | **52 / 52** |

<sub>바닐라 자체도 청크 로드 순서에 따라 데코레이션 순서가 달라지므로 저장된 오라클은 진단 지표로 활용합니다.</sub>

### 게임플레이 및 프로토콜 777 커버리지

| 도메인 | 구현 범위 |
|---|---|
| **프로토콜 777 및 아이템** | Play/Configuration/Login/Status 코덱, AES/CFB8, 서명 채팅, `PlayPingRequest`/`PlayPongResponse`, `GameRuleValues`/`SetGameRule`, `DamageEvent`, 모루 `CustomName` 텍스트 컴포넌트, 26.3 아이템 컴포넌트 와이어 인코딩(`firework_explosion`, `fireworks`, `pot_decorations`, `block_state`, `suspicious_stew_effects` 등). |
| **몹 및 엔티티** | 몹 **90/90** (26.3 `Creaking` + `creaking_heart` 수명주기, `HappyGhast`, `CopperGolem`, `SulfurCube`, `Warden`, `Breeze`, `Armadillo`, `Bogged`, `EnderDragon`, `Wither` 포함), 엔티티 **161/161**, 주민 거래/가십/스케줄, 교배, 끈, 탈것, 철퇴(Mace)·돌풍(Wind Burst) 전투. |
| **월드 메커니즘** | 블록 엔티티 **49/49**, 인챈트 **43/43**, 상태 효과 **40/40**, 레드스톤, 피스톤, 호퍼, 양조, 신호기, 금고(Vault), 유체, 불, 중력, `SculkPatch` 깊은 어둠 확산, 네더·엔드 차원 포탈. |
| **전리품·조합·명령어** | 데이터 기반 26.3 전리품 테이블(확장 `location_check`, `set_item`, `set_fireworks`, `set_custom_model_data`, `set_random_dyes`), 전체 조합/대장장이/석재 절단/화로/양조, 명령어 루트 **94/94** 및 게임 규칙([`COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)). |

---

## 빠른 시작 및 배포

### 요구 사항

- **Rust stable** (Edition 2024)
- **Java 25 JDK** (최초 1회 `ferrite-fetch`로 바닐라 26.3 데이터 로컬 추출용)
- **WebView2** (Windows GUI 전용, `--headless` 및 Linux 불필요)

### 소스에서 실행

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
cargo run -p ferrite-fetch                   # 26.3 바닐라 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

최초 실행 시 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)를
확인한 뒤 `eula=true`로 설정하고 다시 실행하세요.

```sh
# 검증 및 PGO 릴리스 빌드
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
bash tools/pgo-release.sh                    # Windows: pwsh -File tools/pgo-release.ps1
```

### Docker 및 `systemd`

포함된 [`Dockerfile`](Dockerfile)은 `ferrite-server`와 `ferrite-convert`를 경량 `debian:bookworm-slim`
이미지로 빌드하며 `:25565`(게임), `:25575`(RCON), `:9100`(Prometheus `/metrics`) 포트를 노출합니다.

```sh
docker build -t ferrite-mc .
docker run -d --name ferrite \
  -p 25565:25565 -p 25575:25575 -p 9100:9100 \
  -v ferrite-data:/data \
  ferrite-mc
```

Linux 서버용 보안 강화 유닛 파일은 [`deploy/ferrite.service`](deploy/ferrite.service)에 제공됩니다.

<details>
<summary><b>주요 <code>ferrite.toml</code> 설정 항목</b> — 전체 가이드는 <a href="docs/CONFIG.md">docs/CONFIG.md</a></summary>

<br>

[`ferrite.toml.example`](ferrite.toml.example)을 실행 디렉터리의 `ferrite.toml`로 복사해 사용하세요(모든 키 생략 가능):

| 키 | 기본값 | 설명 |
|---|---|---|
| `bind-address` | `"0.0.0.0:25565"` | 게임 서버 바인드 주소 |
| `online-mode` / `enforce-secure-profile` | `true` / `true` | Mojang 정품 인증 및 서명 채팅 강제 |
| `storage` / `compression` | `"fworld"` / `"auto"` | `"fworld"`(LZ4 + xxh32) 또는 `"anvil"`(`.mca`) |
| `generator` | `"rust"` | `"rust"`(순수 Rust 26.3 월드젠) 또는 `"superflat"` |
| `threads` / `lighting-pool` | `0` / `false` | 워커 스레드(`0` = 자동) 및 병렬 라이팅 풀 |
| `forwarding` | `"none"` | `"none"`, `"velocity"`, `"bungee"` 프록시 포워딩 |
| `network.send-queue-bytes` | `2097152` | 연결당 송신 큐 한도(고시야 부하 시 `16–32 MiB` 권장) |
| `network.writer-offload-bytes` | `4096` | 임계치 이상 배치의 압축·암호화 워커 오프로드 |
| `plugins.enabled` / `plugins.auto-convert-native` | `false` / `false` | 임베디드 JVM 호스트 및 `.jar` → Rust C-ABI v2 자동 변환 |

</details>

---

## 워크스페이스 (28개 크레이트)

| 계층 | 크레이트 | 역할 |
|---|---|---|
| **프로토콜·네트워크** | `ferrite-protocol`, `ferrite-net`, `ferrite-text` | 26.3/777 패킷 코덱, 프레이밍, CFB8 암호화, `SharedFrame`, 라이터 오프로드, 속도 제한, 텍스트 컴포넌트 |
| **리전 코어** | `ferrite-region`, `ferrite-math` | Folia 스타일 리저나이저, 병렬 리전 스케줄러, AABB/벡터/레이캐스트 수학 |
| **월드·월드젠** | `ferrite-world`, `ferrite-worldgen`, `ferrite-light`, `ferrite-nbt`, `ferrite-data`, `ferrite-fetch` | 청크, `.fworld`/Anvil IO, SIMD 밀도/바이옴/구조물, 병렬 라이팅 풀, NBT/SNBT, 바닐라 26.3 데이터 테이블·순수 Rust 추출기 |
| **게임플레이** | `ferrite-entity`, `ferrite-fluid`, `ferrite-inventory`, `ferrite-item`, `ferrite-recipe`, `ferrite-loot` | 몹·AI, 유체, 컨테이너 메뉴, 아이템 컴포넌트·와이어 코덱, 조합법, 전리품 테이블 |
| **명령·운영** | `ferrite-command`, `ferrite-admin`, `ferrite-profiler`, `ferrite-config`, `ferrite-console` | Brigadier 디스패처, 게임 규칙, 밴/OP/화이트리스트, `/tps`/`/mspt`/플레임그래프, TOML 설정, 콘솔 |
| **플러그인** | `ferrite-plugin-host`, `ferrite-jvm`, `ferrite-dynamic-plugins`, `ferrite-plugin-convert`, `ferrite-plugin-meta` | 임베디드 JVM Paper/Spigot 호스트, JNI 브리지, C-ABI v2 네이티브 로더, `.jar` 바이트코드 변환기, 메타데이터 |
| **서버 바이너리** | `ferrite-server` | CLI 및 Windows Tauri 2 데스크톱 앱, 월드 루프 배선, RCON, Prometheus `/metrics`, `ferrite-convert` |

---

## 현재 상태 및 문서

| 상태 | 내용 |
|---|---|
| ✅ **자동 검증 완료** | 프로토콜 26.3/777, 암호화, 서명 채팅, Velocity/Bungee, 리전 멀티스레딩, `.fworld`/Anvil IO, 병렬 라이팅, 전 차원 순수 Rust 월드젠(구조물 52/52), 몹 90/90, 엔티티 161/161, 블록 엔티티 49/49, 인챈트 43/43, 상태 효과 40/40, 레드스톤/피스톤/호퍼/양조/신호기, 네더·엔드 보스전, 명령어 루트 94/94, 비-NMS Paper/Bukkit API 커버리지, Ubuntu/Windows PGO 릴리스. |
| ⛔ **수동 확인 대기** | 실제 Minecraft 26.3 클라이언트 화면/UI 검증([`docs/manual-checklist.md`](docs/manual-checklist.md)) 및 물리 Windows 데스크톱 Tauri 2 창 확인. |

| 문서 | 내용 |
|---|---|
| [`docs/README.md`](docs/README.md) | 전체 문서 색인 |
| [`docs/CONFIG.md`](docs/CONFIG.md) · [`docs/CONFIG-PAPER.md`](docs/CONFIG-PAPER.md) | `ferrite.toml` 및 Paper/Bukkit 설정 레퍼런스 |
| [`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md) | 94개 명령어 루트 구현 현황 |
| [`docs/OPTIMIZATIONS.md`](docs/OPTIMIZATIONS.md) | 성능 최적화 및 핫패스 개선 이력 |
| [`docs/perf/v1.1.1/README.md`](docs/perf/v1.1.1/README.md) | `v1.1.1` 릴리스 매트릭스: 13개 봇 시나리오, 틱 단계별 시간, 월드젠, SLP 및 스토리지 |
| [`docs/perf/v1.1.0/README.md`](docs/perf/v1.1.0/README.md) | `v1.1.0` 릴리스 매트릭스: 100–1,000봇, 수신 처리량, 월드젠 및 SLP (이전) |
| [`docs/perf/v1.0.9/README.md`](docs/perf/v1.0.9/README.md) · [`v1.0.9-extreme`](docs/perf/v1.0.9-extreme/README.md) | `v1.0.9` 벤치마크, 5개 버전 성능 추이 및 1,000봇 극한 부하 리포트(과거 기록) |
| [`docs/perf/v1.0.6/README.md`](docs/perf/v1.0.6/README.md) · [`v1.0.6-extreme`](docs/perf/v1.0.6-extreme/README.md) | `v1.0.6` 벤치마크 및 극한 부하 리포트(과거 기록) |
| [`docs/perf/2026-12-07/README.md`](docs/perf/2026-12-07/README.md) | 로케이터 바 샤딩 A/B (400/800봇, 교차 실행, 원시 로그) |
| [`docs/BACKLOG.md`](docs/BACKLOG.md) | 미완료 과제 및 마일스톤 기록 |

---

## 법적 고지

Ferrite는 Mojang의 코드나 에셋을 배포하지 않습니다. 바닐라 데이터는 공식 서버 jar에서 로컬
`vanilla/` 디렉터리(gitignore 처리)로 추출해 사용합니다. Minecraft는 Mojang Studios의 상표이며,
Ferrite는 Mojang 또는 Microsoft와 제휴하지 않은 비공식 프로젝트입니다.

**GPL-3.0-or-later** 라이선스로 배포됩니다([`LICENSE`](LICENSE)). 서드파티 고지는 [`NOTICE.md`](NOTICE.md)를 참고하세요.
