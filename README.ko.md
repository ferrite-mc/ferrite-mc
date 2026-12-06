<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — Rust로 작성한 Minecraft 서버">

<p>
  <a href="https://github.com/ferrite-mc/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v0.5.0%20pre--release-e11d48?style=flat-square" alt="v0.5.0 프리릴리스"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-2024-3f3f46?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024"></a>
  <a href="https://minecraft.net"><img src="https://img.shields.io/badge/Minecraft-26.3%20%C2%B7%20777-3f3f46?style=flat-square" alt="Minecraft 26.3, 프로토콜 777"></a>
  <a href="crates/ferrite-server/ui"><img src="https://img.shields.io/badge/Windows-Tauri%202-3f3f46?style=flat-square" alt="Windows 데스크톱 앱"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-3f3f46?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p>
  <a href="#성능">성능</a> ·
  <a href="#윈도우-앱">윈도우 앱</a> ·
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
| **하나의 월드 루프가 아닌 리전** | 활성 청크는 엔티티와 블록 업데이트를 소유하는 리전에 속합니다. 각 리전은 자체 스케줄러 스레드에서 틱하며, 리전 간 이동·레드스톤·포탈은 전역 틱 락 대신 핸드오프 프로토콜로 경계를 넘습니다. |
| **바닐라가 곧 명세** | 지형, 바이옴, 구조물, 전리품, 레시피, 블록 동작은 26.3 데이터 리포트에서 나옵니다. 월드젠은 바닐라 오라클과 블록 단위로 대조합니다. |
| **처음부터 네이티브** | 프로토콜 코덱, 암호화, 청크 스토리지, 라이팅, 엔티티 AI, Paper/Spigot 플러그인 호스트가 모두 프로세스 안에서 실행됩니다. JVM 없이 단일 바이너리입니다. |

## 성능

`2140fbf6` (2026-12-06), 공유 12-vCPU Xeon 8358에서 측정했습니다. 저장소의 모든 하니스를 다시
돌렸고, 원시 로그와 방법·한계는
[**상세 벤치마크 리포트**](docs/perf/2026-12-06/README.md)에 있습니다.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-overview.png" alt="Ferrite 벤치마크 개요: 400봇 평균 MSPT 4.66 ms, 접속 p50 3.97 ms, 월드젠 92 chunks/s" width="100%">
</p>

400봇에서 fixture 월드는 틱당 평균 **4.661 ms**(`p99 18.243 ms`, 최악 30.889 ms), superflat 월드는
**2.166 ms**입니다. 접속 `p50`은 **3.974 ms**이며 400/400 클라이언트가 모두 접속해 30초 주행을
마쳤습니다.

<p align="center">
  <img src="docs/perf/2026-12-06/bench-bots.png" alt="Ferrite 봇 동시 접속: 100/400봇의 평균·p99 MSPT와 접속 지연" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06/bench-worldgen.png" alt="12스레드까지 확장되는 순수 Rust 월드젠과 차원별 처리량" width="100%">
</p>

월드젠은 순수 Rust입니다. Overworld 전체 피처와 구조물 20종을 포함해 12스레드에서
**92.0 chunks/s**(1스레드 대비 **5.26×**), Nether **202.8 chunks/s**, End **1,632 chunks/s**입니다.
`.fworld` v3 증분 플러시는 더티 청크 4개에 **1.28 ms**, `SharedFrame` 브로드캐스트는 200명 청크
팬아웃을 **68.33 ms에서 0.36 ms**로 줄입니다(**189.8×**).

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

호스트가 공유 환경(1분 부하 샘플 `6.4–9.7`)이므로 같은 실행 안의 행끼리만 비교합니다.
전체 표와 A*·팔레트 마이크로벤치마크: [2026-12-06 리포트](docs/perf/2026-12-06/README.md).

</details>

### 극한 부하

같은 빌드를 **1,000봇**, 시야 거리 2–16, **초당 595회 접속** 폭주까지 밀어붙였습니다. 이제 서버
시야는 `BOTS_SERVER_VIEW`로 명시합니다. 이전 실행은 클라이언트의 `view=10`을 기록했지만
프로세스 안 서버는 시야 2로 스트리밍하고 있었습니다.

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-scaling.png" alt="Ferrite 극한 부하: 시야 2에서 100~1,000봇의 평균·p99 MSPT, 1,000봇은 평균 9.48 ms·p99 36.5 ms" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-views.png" alt="Ferrite 시야 거리별 부하: 800봇 시야 10은 평균 58.5 ms, 시야 6에서 2 MiB 큐는 800명 중 592명을 끊음" width="100%">
</p>

<p align="center">
  <img src="docs/perf/2026-12-06-extreme/extreme-joins.png" alt="Ferrite 접속 폭주: 800봇 1.34초, 1,000봇 5.96초에 전원 접속·주행" width="100%">
</p>

시야 2에서 1,000봇은 평균 **`9.48 ms`**(`p99 36.5 ms`)이고, 시야 10의 800봇은 **16.2 TPS**로
떨어지며, 시야 6에서 기본 2 MiB 큐는 **800명 중 592명**을 끊습니다.

<details>
<summary><b>극한 부하 상세</b> — 실행별 표, 큐 정책, 접속 폭주, 방법</summary>

<br>

- **1,000봇 · 시야 2** — 1,000/1,000 접속·주행, 평균 **`9.479 ms`**, `p99 36.527 ms` (`max 71.155 ms`), 피크 `1,046 MiB`.
- **800봇 · 시야 10** — 평균 **`58.497 ms`**, `p99 105.554 ms`, **16.2 TPS**로 50 ms 예산 초과.
- **800봇 · 시야 6 · 2 MiB 큐** — **208/800**만 주행 완료. 16 MiB에서는 800/800이 `22.154 ms`로
  통과했습니다. 기본값은 느린 클라이언트를 끊는 정책이며, 낮은 틱이 빨라진 것은 아닙니다.
- **800봇 1.34초 접속** — 초당 595회, 접속 `p50 22.364 ms`, `p99 548.962 ms`, 전원 주행.

| 실행 | 평균 / p99 MSPT | 접속 `p50` / `p99` | 피크 RSS | 결과 |
|---|---:|---:|---:|---|
| 1,000봇 · 시야 2 | `9.48 / 36.53 ms` | `13.2 / 895.8 ms` | `1,046 MiB` | 1,000/1,000 주행 |
| 800 · 시야 10 | `58.50 / 105.55 ms` | `48.7 / 728.3 ms` | `1,088 MiB` | 30초에 486틱 (16.2 TPS) |
| 400 · 시야 10 | `38.48 / 67.00 ms` | `7.2 / 72.3 ms` | `659 MiB` | 400/400 주행 |
| 200 · 시야 16 | `27.66 / 47.98 ms` | `14.7 / 72.7 ms` | `511 MiB` | 200/200 주행 |
| 800 · 시야 6 · 2 MiB | `8.18 / 26.29 ms` | `3.9 / 11.1 ms` | `349 MiB` | **208/800** 생존 |
| 800 · 시야 6 · 16 MiB | `22.15 / 57.39 ms` | `28.2 / 666.7 ms` | `966 MiB` | 800/800 주행 |
| 800 · 1 ms 접속 폭주 | `8.37 / 30.07 ms` | `22.4 / 549.0 ms` | `867 MiB` | 800/800 주행 |
| 800 · 정지 | `4.95 / 21.77 ms` | `12.4 / 155.7 ms` | `578 MiB` | 800/800 접속 |

봇은 서버와 같은 프로세스, 같은 12 vCPU에서 돌기 때문에 CPU·RSS에는 클라이언트가 포함됩니다.
호스트는 공유 환경이었고 1분 부하 샘플은 `5.67`에서 `16.01`까지 올라갔습니다. 높은 시야 행은
연결당 송신 큐를 16–32 MiB로 올려 slow-client 정책이 아닌 틱 비용을 측정했고, 2 MiB 행은 그
정책의 결과입니다. 각 실행은 마지막 접속 후 30초 주행입니다. 전체 방법과 `/forceload` 수치,
원시 로그: [극한 부하 리포트](docs/perf/2026-12-06-extreme/README.md).

</details>

### 다른 서버 소프트웨어와 비교

<p align="center">
  <img src="docs/perf/2026-12-06/bench-servers.png" alt="Ferrite, Folia, Pumpkin, Paper, Vanilla 26.3의 콜드 부팅·유휴 메모리·100봇 접속 지연 비교" width="100%">
</p>

5종 비교는 **2026-12-01** 실행이며 위 수치를 위해 다시 돌린 것이 아닙니다. 외부 서버 jar와
하니스는 이 저장소에 포함되어 있지 않습니다. Ferrite 열은 같은 하니스에서 측정한 이전
빌드이므로, 이 패널은 동일 조건의 스냅샷 하나로 읽어야 하며 현재 빌드에 대한 주장이 아닙니다.

| 지표 | **Ferrite** | Folia 26.3 | Pumpkin 0.2.2 | Paper 26.3 | Vanilla 26.3 |
|---|---:|---:|---:|---:|---:|
| 콜드 부팅 완료 | **`69 ms`** | 11,646 ms | 146 ms | 13,331 ms | 9,106 ms |
| 유휴 `VmRSS` | **`44 MB`** | 2,255 MB | 66 MB | 2,210 MB | 1,736 MB |
| 100봇 접속 `p50` | **`45.6 ms`** | 3,427 ms | 114 ms | 603 ms | 182 ms |
| 100봇 피크 `VmRSS` | **`143 MB`** | 2,527 MB | 625 MB | 2,586 MB | 2,095 MB |
| 상태 리스너, `c=64` (1 proc) | **`6,493 req/s`** | 5,531 | 6,241 | 4,917 | 5,131 |

그 실행에서 20봇 접속은 Pumpkin이 Ferrite보다 빨랐습니다(`28.6` vs `53.1 ms`). 이후 Ferrite의
접속 경로가 개선되어 저장소 하니스 기준 400봇 `p50 3.97 ms`를 기록했지만, 외부 하니스를 여기서
재현할 수 없으므로 비교 표는 원래 값을 유지합니다.
[전체 표와 방법](docs/perf/2026-12-01/README.md).

## 윈도우 앱

Ferrite는 Windows에서 **Tauri 2 데스크톱 창**으로 실행됩니다. 브라우저에 터미널을 띄운 것이
아니라 1080×720 프레임리스 애플리케이션 셸이며, 웹뷰는 11개의 IPC 명령으로 Rust와 통신합니다.
게임 루프는 자체 Tokio 런타임을 가진 별도 스레드에서 돌기 때문에 화면이 느려지거나 콘솔을
닫아도 틱이 멈추지 않습니다.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite 윈도우 앱 콘솔: 실시간 로그, 상태 칩, 필터, 명령 독" width="100%">
</p>

<sub>스크린샷은 실제 [`crates/ferrite-server/ui`](crates/ferrite-server/ui) 프론트엔드를 헤드리스
브라우저에서 데모 데이터로 렌더한 것이며, Windows 바탕화면에서 캡처한 화면이 아닙니다.</sub>

### 콘솔

로그 화면이 창 전체를 씁니다. 떠 있는 툴바에는 주소·프로토콜·버전과 실시간 TPS/MSPT가 항상
보이고, 검색(`Ctrl+F`), 레벨 필터(`ALL` / `WARN+` / `ERROR`), 자동 스크롤, 표시 로그 복사,
지우기(`Ctrl+L`)가 있습니다. 아래 독에는 `list`, `tps`, `save-all`, `plugins`, `help` 원클릭
칩과 `↑`/`↓` 기록이 있는 명령줄, 줄 수 표시가 있습니다. 들어오는 로그는 ANSI 코드를 제거하고
애니메이션 프레임 단위로 묶어 붙이며, 시끄러운 모드가 창을 무한히 키우지 않도록 2,500줄로
제한합니다.

### 실시간 대시보드

<p align="center">
  <img src="docs/assets/ui/ui-dashboard-dark.png" alt="Ferrite 실시간 대시보드: TPS, MSPT, 네트워크, 월드젠 차트와 누적 카운터" width="100%">
</p>

Rust 메트릭 모듈의 1Hz 스냅샷으로 6개의 KPI 카드 — 5초 TPS, 평균 MSPT, MSPT p95/p99, 접속자,
네트워크 RX/TX, 월드젠 속도 — 를 채우고, 120초 기록을 가진 캔버스 차트 4개를 그립니다. TPS는
20틱 목표선, MSPT는 평균/p95/p99, 네트워크는 수신/송신, 월드젠은 초당 청크와 청크당 생성
시간입니다. 하단에는 누적 생성 청크, 평균·최근·최대 생성 시간, 총 송수신, 누적/차단 접속이
계속 표시됩니다.

### 서버와 경쟁하지 않는 설정

<p align="center">
  <img src="docs/assets/ui/ui-settings-dark.png" alt="Ferrite 윈도우 설정: 스토리지, 스레딩, 네트워크 파이프라인, 스냅샷" width="100%">
</p>

설정은 스토리지(`.fworld` 또는 Anvil), 압축, 워커 스레드(`0` = 하드웨어 병렬성), 병렬 라이팅
풀, 압축 임계값·레벨, 비압축 패킷 폴백, 라이터 오프로드, 배칭 대기, 최대 연결을 담은 벤토
그리드입니다. 서버가 실행 중이면 런타임 설정 컨트롤이 잠기고, **설정 저장**은 `ferrite.toml`로 쓰기
전에 형식을 검증하며 `ferrite.toml.bak`을 남깁니다. **스냅샷 백업**은 타임스탬프가 붙은
`.fworld`를 `backups/`에 즉시 만들고 최소 6개를 보관합니다.

### 고급 편집기

<p align="center">
  <img src="docs/assets/ui/ui-config-dark.png" alt="Ferrite 고급 ferrite.toml 편집기와 검증 상태" width="100%">
</p>

**고급** 탭은 `ferrite.toml` 원문을 편집합니다. 시드, 시야 거리, 최대 인원, MOTD, 온라인 모드,
RCON, 포워딩 등 모든 키를 다룹니다. `Ctrl+S`로 저장하고 `Tab`은 공백 두 칸을 넣으며, 저장 전에
실제 `Config`로 파싱해 검증한 뒤 기존 파일을 교체하고 같은 `.bak`을 남깁니다.

### 라이트 테마와 나머지 셸

<p align="center">
  <img src="docs/assets/ui/ui-console-light.png" alt="라이트 테마의 Ferrite 콘솔" width="100%">
</p>

- **5개 언어.** 한국어, 영어, 일본어, 중국어, 스페인어를 UI와 서버 로그에 함께 적용하며,
  `set_log_language`로 재시작 없이 즉시 전환합니다.
- **다크·라이트.** 양방향 중성 글래스 테마를 사용자별로 기억합니다.
- **프레임리스 창.** 최소화·최대화·닫기 버튼을 직접 그린 타이틀바, 드래그 이동, 더블클릭
  최대화를 지원합니다.
- **안전한 종료.** 서버가 실행 중일 때 창을 닫으면 확인을 받고 월드를 저장한 뒤 종료합니다.
  30초 워치독이 멈춘 서버 때문에 보이지 않는 창이 남는 것을 막습니다.
- **첫 실행 EULA.** 첫 시작 시 `eula.txt`를 쓰고 종료하며, 창이 이 단계를 안내하고
  `eula=true`를 기다립니다.

| 단축키 | 동작 |
|---|---|
| `Ctrl+F` | 로그 검색으로 이동 |
| `Ctrl+L` | 콘솔 지우기 |
| `Ctrl+S` | 고급 편집기에서 `ferrite.toml` 저장 |
| `↑` / `↓` | 명령 기록 이동 |
| `Esc` | 검색을 지우고 명령줄로 복귀 |
| `Tab` | TOML 편집기에 공백 두 칸 |

**실행.** Windows 릴리스는 `ferrite-server.exe`(Tauri 창이 함께 빌드됨), 변환기, 도구가 든
포터블 ZIP입니다. WebView2가 필요합니다. `ferrite-server.exe`를 `--headless` 없이 실행하면
창이 열리고, `--headless`는 일반 콘솔로 실행하며 Linux에서는 항상 이 모드입니다.

```powershell
# Windows에서 소스로 실행
cargo run --release -p ferrite-server
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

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
앱은 WebView2 런타임이 추가로 필요합니다.

```sh
source tools/env.sh                          # Linux / Git Bash  (PowerShell: . .\tools\env.ps1)
python tools/fetch_vanilla.py                # 26.3 데이터 로컬 추출 (최초 1회)
cargo run --release -p ferrite-server -- --headless --storage fworld --lighting-pool
```

첫 실행 시 `eula.txt`를 생성하고 종료합니다. [Minecraft EULA](https://aka.ms/MinecraftEULA)에
동의하면 `eula=true`로 수정 후 다시 실행하세요. Windows에서 `--headless` 없이 실행하면
Tauri 창이 열립니다([설정 가이드](docs/CONFIG.md)).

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
| ⛔ **수동 검증 대기** | 실제 Minecraft 26.3 클라이언트 화면/UI 검증([체크리스트](docs/manual-checklist.md))과 실제 Windows 데스크톱에서의 Tauri 창 |

전체 작업 이력은 [`docs/BACKLOG.md`](docs/BACKLOG.md), 명령 커버리지는
[`docs/COMMANDS-STATUS.md`](docs/COMMANDS-STATUS.md)에서 관리합니다.

## 법적 고지

Ferrite는 **Mojang의 코드나 에셋을 배포하지 않습니다.** 바닐라 데이터는 사용자 환경에서 공식
서버 jar로 추출해 `vanilla/`(gitignore)에 둡니다. Minecraft는 Mojang Studios의 상표이며, Ferrite는
Mojang·Microsoft와 무관한 비공식 프로젝트입니다.

**GPL-3.0-or-later**로 배포됩니다([`LICENSE`](LICENSE)). 출처 표기는
[`NOTICE.md`](NOTICE.md)에 있습니다.
