<div align="center">

<img src="docs/assets/ferrite-hero.svg" width="100%" alt="Ferrite — Rust로 작성한 Minecraft Java 26.3 서버">

<p>
  <a href="https://github.com/yxshadxw/ferrite-mc/releases"><img src="https://img.shields.io/badge/release-v1.2.2-e11d48?style=flat-square" alt="v1.2.2"></a>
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

| 800봇 · view 10 | 1,000봇 · view 2 | 월드젠 (12스레드) | 청크 팬아웃 |
| :---: | :---: | :---: | :---: |
| **`30.53 ms`** 평균 · **`56.44 ms`** p99 | **`9.20 ms`** 평균 · **`28.27 ms`** p99 · **`1,270.7 MiB`** 피크 RSS | **`113.4`** ch/s · 1T **`19.4`** | **`195.2×`** SharedFrame |
| `15.68 ms` @ 800·v6 · **`12.22k/s`** SLP | 네더 **`193.0`** · 엔드 **`1,858`** | 구조물 **`52/52`** · 명령어 **`94/94`** | `69.34 → 0.36 ms` 팬아웃 |

</div>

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

> **v1.2.2 릴리스 벤치마크:** 800봇 view 10 **`30.53 ms`** 평균 / **`56.44 ms`** p99(4회 중 최고),
> 800 view 6 **`15.68 ms`** / **`31.57 ms`** p99, 월드젠 12스레드 **`113.4 chunks/s`**(1스레드 `19.4`).
> 64청크 `.fworld` zstd 전체 저장 **`45.68 ms`**, SLP 파이프라인 **`12,218.7 req/s`**.
> **13개 전체 시나리오**를 공유 호스트 load `5.28–15.82`에서 측정했습니다 —
> [v1.2.2 리포트](docs/perf/v1.2.2/README.md).

### `v1.2.2` 전체 벤치마크

<p align="center">
  <img src="docs/perf/v1.2.2/latency-tail.png" alt="Ferrite v1.2.2 13개 시나리오의 평균·p99·p99.9 틱 시간, 로그 스케일" width="100%">
</p>

| 시나리오 | 평균 / `p99` / `p99.9` | 접속 `p50` / `p99` | 피크 RSS | CPU | Δ `p99` vs 1.2.1 |
|---|---:|---:|---:|---:|---:|
| 800봇 · Fixture view 10 | **`30.533 / 56.439 / 66.566 ms`** | `35.11 / 808.01 ms` | `1,207.4 MiB` | 681.4% | +4.7% |
| 1,000봇 · Fixture view 2 | **`9.196 / 28.265 / 39.728 ms`** | `16.65 / 674.87 ms` | `1,270.7 MiB` | 644.9% | -3.8% |
| 800봇 · Fixture view 6 | **`15.680 / 31.571 / 43.261 ms`** | `14.31 / 606.06 ms` | `1,131.5 MiB` | 661.9% | **-9.6%** |
| 400봇 · Fixture view 10 | **`22.131 / 44.651 / 54.133 ms`** | `9.49 / 54.58 ms` | `674.6 MiB` | 615.3% | -2.8% |
| 400봇 · Fixture view 6 | **`10.516 / 29.955 / 35.142 ms`** | `5.15 / 42.22 ms` | `609.6 MiB` | 450.0% | +8.1% |
| 200봇 · Fixture view 16 | **`17.426 / 35.623 / 43.524 ms`** | `11.35 / 71.78 ms` | `498.3 MiB` | 303.0% | -6.0% |
| 400봇 · 10 forceloaded chunks | **`11.032 / 30.888 / 36.981 ms`** | `5.49 / 41.89 ms` | `617.9 MiB` | 423.8% | -0.4% |
| 800봇 · 정지 상태 | **`9.380 / 24.279 / 28.594 ms`** | `6.16 / 35.78 ms` | `762.3 MiB` | 236.1% | -1.3% |
| 400봇 · 1 ms 접속 폭주 | **`4.808 / 17.663 / 24.217 ms`** | `5.46 / 69.44 ms` | `442.4 MiB` | 378.0% | +0.8% |
| 400봇 · Fixture view 2 | **`4.614 / 15.688 / 19.524 ms`** | `4.15 / 25.35 ms` | `428.7 MiB` | 341.1% | +5.8% |
| 100봇 · Fixture view 2 | **`1.989 / 10.440 / 15.567 ms`** | `3.83 / 6.07 ms` | `182.1 MiB` | 45.6% | -5.3% |
| 400봇 · Superflat | **`2.078 / 11.102 / 24.430 ms`** | `4.22 / 40.77 ms` | `305.9 MiB` | 342.9% | +12.5% |
| 100봇 · Superflat | **`0.645 / 2.084 / 4.610 ms`** | `3.65 / 6.04 ms` | `130.4 MiB` | 36.3% | +45.0% |

<p align="center">
  <img src="docs/perf/v1.2.2/bench-version-delta.png" alt="v0.5.0부터 v1.2.2까지 800봇 view 10, 1,000봇 view 2, 100봇 슈퍼플랫 틱 시간 추이" width="100%">
</p>

<sub>같은 공유 호스트에서 측정한 릴리스 추이. 800/view 10은 v0.5.0의 58.50 ms에서 이번 30.53 ms입니다. 각 점은 공개된 중앙값이며, 시나리오별 차트는 전체 리포트에 있습니다.</sub>

800 view 10은 1.2.1보다 **최대 약 5% 느리거나 사실상 동일**합니다. 4회 중 최고가 `30.53 / 56.44 ms`이고
1.2.1은 `29.22 / 53.89 ms`였으며, 나머지 세 샘플은 load `12.9–17.2`에서 `31.01–31.03 ms`입니다
(1.2.1의 추가 샘플은 `16.5–19.6`에서 `30.4–30.6 ms`). 동일 부하 A/B가 아닙니다. 가장 분명한 개선은
800 view 6(`-7.3%` 평균, `-9.6%` `p99`)과 1,000 view 2 접속 `p99`(`897.98 → 674.87 ms`)입니다.
800 view 10 피크 RSS는 `1,418.1 → 1,207.4 MiB`로 줄었습니다. 100봇 superflat `p99`
(`1.44 → 2.08 ms`)는 `0.645 ms` 평균 위의 타이머 해상도 노이즈입니다. 대부분 단일 런이며, 전체
리포트에 원시 로그와 800 view 10 네 샘플이 있습니다.

월드젠은 `worldgen_bench`로 다시 측정했습니다: **1스레드 `19.4 cps`, 4스레드 `68.1`, 12스레드
`113.4`**(1.2.1: `15.5 / 51.8 / 81.7`), 네더 `193.0 cps`, 엔드 `1,858.2 cps`. 프리젠은 512/1,024/2,048
청크에서 `118.2 / 106.7 / 113.8 cps`(기존 캐시 경로 대비 `1.86× / 1.49× / 1.41×`)입니다.
`.fworld` v4 zstd는 64청크를 `45.68 ms`에 저장하고 증분 flush `1.78 ms`, 콜드 로드 `0.15 ms`,
블롭 `502,795 B`입니다.

### Paper · Folia · Pumpkin · Vanilla 26.3 비교

| 지표 | **Ferrite 1.2.2** | Paper 26.3 | Folia 26.3 | Pumpkin 0.2.2 | Vanilla 26.3 | **Ferrite vs Paper / Folia** |
|---|---:|---:|---:|---:|---:|---:|
| 100봇 접속 `p50` | **`3.65 ms`** | 603 ms | 3,427 ms | 114 ms | 182 ms | **165× / 939× 빠름** |
| 100봇 피크 `VmRSS` | **`130.4 MiB`** | 2,586 MiB | 2,527 MiB | 625 MiB | 2,095 MiB | **19.8× / 19.4× 메모리 절감** |

> [!NOTE]
> Ferrite 열은 **2026-12-09 v1.2.2 매트릭스**입니다. 나머지 네 서버는 저장소에 포함되지 않은 외부
> 하니스로 측정한 **2026-12-01** 스냅샷이며, 콜드 부트·유휴 메모리는 1.2.2 측정 범위가 아니므로
> 다시 적지 않았습니다. Ferrite 접속 값은 1.2.2에서 측정한 **`3.65 ms p50`**입니다.
> [5종 비교 방법·원본 표](docs/perf/2026-12-01/README.md).

### 이전 벤치마크

1.2.1 13개 시나리오 매트릭스는 [`docs/perf/v1.2.1/README.md`](docs/perf/v1.2.1/README.md)에 보관되어 있고,
1.1.3·1.1.4는 [`v1.1.3`](docs/perf/v1.1.3/README.md), [`v1.1.4`](docs/perf/v1.1.4/README.md)에 있습니다.
이전 마이크로벤치마크는 [1.2.0 리포트](docs/perf/v1.2.0/README.md)가 기준입니다. 이전 수치를 현재 값으로
제시하지 않습니다.

## 윈도우 앱

Windows에서는 `ferrite-server.exe`에 네이티브 **Tauri 2 데스크톱 창**(`1080×720` 프레임리스 셸)이
내장됩니다. 웹뷰는 11개 IPC 명령으로 Rust와 통신하고, 게임 루프는 별도 스레드와 독립 Tokio
런타임에서 실행되므로 화면 리페인트나 콘솔 종료가 틱을 막지 않습니다. 1.1.3부터는 콘솔이
스테이지 안에서 스크롤되어 로그가 쌓여도 명령어 독이 화면 밖으로 밀리지 않고, 웹뷰를
리로드해도 실행 중인 서버 단계와 가동 시간을 복원합니다. 대시보드 차트는 높이만 바뀌는
리사이즈에도 backing store를 맞추고, 벤치 앱은 테마·언어를 저장하고, 부분 업로드를 중복 없이
재시도하며, Alt+F4에서 자식 프로세스를 정리합니다.

<p align="center">
  <img src="docs/assets/ui/ui-console-dark.png" alt="Ferrite 윈도우 앱 콘솔: 실시간 로그, 텔레메트리 칩, 필터, 명령어 독" width="100%">
</p>

<sub>화면은 실제 [`crates/ferrite-server/ui`](crates/ferrite-server/ui) 프론트엔드를 헤드리스 브라우저에서 데모 데이터로 렌더링한 이미지입니다.</sub>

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
  R --> W["ferrite-world<br/>청크 · .fworld v4 / Anvil"]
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
| **스토리지 및 `ferrite-convert`** | 기본 **`.fworld`(`FWRD` v4)**는 청크별 zstd 레코드와 `xxh32` 체크섬으로 원자적 증분 저장(`1.78 ms` / 4청크)과 롤링 스냅샷을 제공합니다. 표준 **Anvil(`.mca`)** 호환 및 `ferrite-convert` CLI(`anvil-to-fworld`, `fworld-to-anvil`, `snapshot`, `verify`, `recompress`)를 포함합니다. |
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
| `storage` / `compression` | `"fworld"` / `"auto"` | `"fworld"`(zstd/LZ4 + xxh32) 또는 `"anvil"`(`.mca`) |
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
| [`docs/perf/v1.2.2/README.md`](docs/perf/v1.2.2/README.md) | `v1.2.2` 전체 매트릭스: 13개 봇 시나리오, 8개 차트, 틱 단계, 접속/RSS/CPU, 월드젠, 프리젠, 스토리지, SLP 및 1.2.1 대비 델타 |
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

---

## 법적 고지

Ferrite는 Mojang의 코드나 에셋을 배포하지 않습니다. 바닐라 데이터는 공식 서버 jar에서 로컬
`vanilla/` 디렉터리(gitignore 처리)로 추출해 사용합니다. Minecraft는 Mojang Studios의 상표이며,
Ferrite는 Mojang 또는 Microsoft와 제휴하지 않은 비공식 프로젝트입니다.

**GPL-3.0-or-later** 라이선스로 배포됩니다([`LICENSE`](LICENSE)). 서드파티 고지는 [`NOTICE.md`](NOTICE.md)를 참고하세요.
