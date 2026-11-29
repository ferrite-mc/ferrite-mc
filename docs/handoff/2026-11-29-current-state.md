# 인수인계서 — 2026-11-29

> **현재 상태 문서.** 기존 `docs/handoff/`의 플러그인 시대 문서와 달리, 이 문서는 2026-11-29
> `main`을 기준으로 다음 작업자를 위한 것이다. 단일 작업 큐는 [`docs/BACKLOG.md`](../BACKLOG.md)이고,
> 이 문서는 맥락·검증 상태·함정·다음 행동만 정리한다.

## 1. 한 줄 상태

`main`은 `036522d4`이고 `origin/main`과 동기화되어 있다. 이 문서의 원래 기준 작업은
**800봇 재측정과 `survival_tick` 17x 회귀 수정**(`aa2e119a`)이며, 400봇 3.2/3.0 ms·800봇
6.0/6.4 ms까지 회복했다. 같은 날 후속으로 **갑옷 인챈트 바닐라 슬롯 수정**(`b6a68ddd`)과
**로케이터 최적화**(`036522d4`)가 들어갔다(§2.4). `cargo fmt`, workspace clippy,
`cargo test --workspace`(2,656 passed / 0 failed / 5 ignored)가 `036522d4`에서 통과했다.
**실제 클라이언트 검증과 라이브 서버 `wirecheck`는 하지 않았다**(EULA 동의 필요).

- 브랜치: `main`
- HEAD: `036522d4 perf: hoist per-receiver lookups out of the locator pair loop`
- 원격: `origin/main` = `036522d4`
- 작업 트리: 이 문서와 `docs/README.md` 갱신을 커밋한 뒤에는 아래 untracked 4개만 남는다.
  - `.orca/`
  - `haru-bot-files.zip`
  - `haru-voice-files.zip`
  - `haru-windows.zip`
- 위 4개는 이 저장소의 산출물이 아니며 **커밋하지 않는다.**

## 2. 이번에 끝난 일

### 2.1 `survival_tick` 회귀 수정 (`aa2e119a`)

2026-11-25 문서의 400봇 2.8 ms와 2026-11-28 측정의 45 ms가 16배 차이 나서 `git bisect`를
했다. 첫 bad commit은 `ff791dd4` (`feat(parity): wire remaining 26.3 interactions and expand
Paper API`)였다.

원인:

- `survival_tick`이 매 틱 모든 플레이어의 갑옷 4칸을 스캔해 Respiration, Frost Walker,
  leather 여부를 계산했다.
- 같은 틱에 `refresh_attributes`가 다시 같은 4칸을 스캔해 Depth Strider, Swift Sneak를
  계산했다.
- 갑옷이 전부 비어 있어도 이 스캔이 돌았다. 봇과 신규 플레이어의 일반 상태가 바로 빈 갑옷이다.
- 프로파일 결과 플레이어당 약 **68 us**(armor 34.3 us + attributes 34.1 us)가 추가됐다.

수정:

- `Region::survival_tick`에서 갑옷 슬롯이 모두 비어 있으면 인챈트 스캔을 생략.
- `Player::refresh_attributes`도 같은 조건으로 Depth Strider/Swift Sneak 스캔을 생략.
- `Region::drop_broken_blocks`가 플레이어마다 `GameRules` 락을 잡던 것을 리전 틱당 1회
  `block_drops` 값 전달로 변경.

변경 파일: [`crates/ferrite-server/src/game/region.rs`](../../crates/ferrite-server/src/game/region.rs)

### 2.2 전후 수치

400봇 still/view10, superflat / fixture 평균:

| 시점 | 400봇 | 800봇 |
|---|---:|---:|
| 회귀 전 기준 `5e76edd2` (11-23) | 2.558 / 2.642 ms | — |
| 마지막 정상 `a6eaf3f2` (11-25) | 2.645 / 2.387 ms | — |
| 회귀 `ff791dd4` (11-27) | 44.845 / 43.961 ms | — |
| 수정 후 `aa2e119a` | **3.225 / 2.981 ms** | **6.012 / 6.448 ms** |

800봇 수정 후 상세:

| World | avg | p50 | p90 | p99 | max | join p50 / p99 | RSS | CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| superflat | 6.012 ms | 5.443 | 6.861 | 20.399 | 36.865 | 44.7 / 61.9 ms | 625.8 MiB | 826.0% |
| fixture | 6.448 ms | 4.506 | 9.791 | 28.555 | 78.391 | 44.5 / 63.1 ms | 907.2 MiB | 839.3% |

100/200/400/800 still 평균(superflat / fixture):

| 봇 | superflat | fixture |
|---:|---:|---:|
| 100 | 1.077 ms | 1.266 ms |
| 200 | 1.688 ms | 1.744 ms |
| 400 | 3.225 ms | 2.981 ms |
| 800 | 6.012 ms | 6.448 ms |

800봇 walk/view2/forceload 2회: **7.149 / 5.921 ms**, **6.588 / 6.264 ms**. 800/800 접속·주행.
`forceload` 추가/제거 시간은 회귀 전후가 런 간 편차 안에서 같다.

**남은 차이:** 수정 후 400봇 평균 3.0-3.2 ms는 11-23의 2.6 ms보다 아직 0.4-0.6 ms 높다.
p99는 8.7/12.5 ms로 11-23의 8.7/16.8 ms와 비슷하거나 좋다. 평균 차이의 원인은 아직
분해하지 않았다. `survival_tick` self time 약 34.5 us가 다음 프로파일링 대상이다.

### 2.4 후속 작업 (`b6a68ddd`, `036522d4`)

**빌드 플래그/할당자 측정 (코드 변경 없음, 2026-11-29, 400봇 still/view10, 교차 측정):**

- `target-cpu=x86-64-v3`와 `native`는 baseline 대비 차이가 ±0.2 ms 이내로 노이즈 수준이었다.
  이식성을 잃을 뿐이라 **바꾸지 않는다.** AVX-512는 Windows 배포 대상과 맞지 않는다.
- `examples/bots`에는 `global_allocator`가 없어 glibc malloc으로 측정된다. 실제 서버
  (`main.rs`)는 mimalloc이다. 하네스에만 mimalloc을 넣고 3라운드 교차 측정하면 평균 MSPT가
  superflat 3.126→2.767 ms(-11.5%), fixture 3.119→2.701 ms(-13.4%), p99 superflat 9.02→3.78 ms,
  CPU 8~10% 감소, RSS 약 40% 증가였다. **이 문서와 `docs/perf/`의 봇 수치는 glibc 기준이라
  실제 서버보다 약 12% 보수적이다.** 이후 하네스에 mimalloc을 **영구 적용**했다(`bots.rs`).
  새 기준(2026-11-29, mimalloc, still/view10, superflat / fixture 평균 MSPT): 400봇
  **2.721 / 2.897 ms**(p99 3.605 / 12.039, RSS 498 / 744 MiB), 800봇 **4.848 / 4.893 ms**
  (p99 11.790 / 15.608, RSS 1,319 / 1,687 MiB, 800/800 접속). **이 날짜 이전의 봇 수치와
  직접 비교하지 말 것.**

**PGO (`tools/pgo.sh`):** 학습(걷기·view 6·forceload·300봇)과 측정(still·view 10·400봇)을 다르게
하고 교차 3라운드로 쟀다. 평균 MSPT superflat 2.824→2.472 ms(-12.4%), fixture 2.849→2.476 ms
(-13.1%). **`examples/bots` 바이너리에서 잰 값이고, 배포용 `ferrite-server`/Windows 릴리스는
PGO 빌드가 아니다.** 릴리스 파이프라인에 넣으려면 실제 서버 바이너리로 학습하고 릴리스마다
프로파일을 다시 만들어야 한다(프로파일은 소스에 묶여 오래되면 효과가 떨어진다).

**좀비 무기 롤 (`62ab4988`):** `Zombie.populateDefaultEquipmentSlots`(Hard 5%/그 외 1%, 철 검·창·삽
1:1:4)를 Zombie/Husk/ZombieVillager에 추가했다. 창 AI(`SpearUseGoal`)는 없어서 철 창 좀비는
창을 들고 근접 공격만 한다. 같은 대상에 방어구 롤(`Mob.populateDefaultEquipmentSlots`, 26.3 등급표는
가죽·**구리**·금·사슬·철·다이아)도 추가했고, 자연 스폰이 항상 Hard 가정(`new_mob`)으로 몹을 만들던
버그(Normal에서도 무기 5%)를 고쳤다. `LocalDifficulty::value()`가 바닐라 유효 난이도와 다르다는
점은 고치지 않고 기록만 했다. 상세와 jar에서 뽑은 상수는 `docs/mob-goal-audit-2026-11-29.md`.

**바닐라 차이 수정 (`b6a68ddd`):** 호흡·물갈퀴·차가운 걸음·신속한 잠행이 갑옷 4칸 전체의
최댓값으로 계산되어, `/give`로 가슴 갑옷에 물갈퀴를 붙이면 효과가 났다. 바닐라 26.3 데이터의
`slots`는 `head`/`feet`/`feet`/`legs`다. `ferrite_entity::combat::{respiration,depth_strider,
frost_walker,swift_sneak}_level`은 이제 해당 슬롯의 `&ItemStack` 하나만 받고 빈 스택이면
컴포넌트를 스캔하지 않고 0을 돌려준다(빈 갑옷 fast path가 슬롯 단위로 좁아졌다). 회귀 테스트:
`armor_attribute_enchantments_only_apply_in_their_vanilla_slot`. 이 테스트가 수정 전 코드에서
실제로 실패하는지는 되돌려 실행해 확인하지 않았다.

**로케이터 최적화 (`036522d4`):** `perf`에서 `ferrite-locator` 스레드가 샘플의 약 22%를 썼다
(로케이터 바는 O(플레이어²)). 수신자별 `spectators.contains`/`ranges.get`을 쌍 루프 밖으로
빼고 `sent` 조회를 쌍당 2회에서 1회로 줄였다. 교차 2라운드에서 로케이터 비중 22.2%/22.4% →
17.9%/17.6%, 프로세스 CPU 약 10%p 감소. **MSPT는 변하지 않았다**(로케이터는 코디네이터
밖 스레드). `perf` 수치에는 같은 프로세스의 봇 클라이언트가 섞여 있다.

**프로파일에서 확인했지만 건드리지 않은 것:** `global-tick/entity-tracking`은 코디네이터에서
직렬로 틱당 약 2.15 ms다(400봇, 한 지점에 밀집). 이미 격자 버킷·변경 감지·최대 8스레드
병렬이며 `perf`에서 `run_tracking_chunk`는 약 2%였다. 밀집 부하에서는 O(n²) 쌍이 본질이라
구조 변경 없이는 이득이 작다고 판단했다.

### 2.3 문서/원자료

- 상세 리포트: [`docs/perf/2026-11-28/800-bots.md`](../perf/2026-11-28/800-bots.md)
- perf 인덱스: [`docs/perf/README.md`](../perf/README.md)
- 프로젝트 메인: [`README.md`](../../README.md) / [`README.en.md`](../../README.en.md)
- 백로그 성능 절: [`docs/BACKLOG.md`](../BACKLOG.md) section 6
- 원자료 14개가 같은 디렉터리에 커밋되어 있다: `quiet-*`, `bisect-*`, `fixed-*`, `old-*`.

## 3. 검증 상태

`036522d4`에서 실제로 실행한 것:

```sh
source tools/env.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

결과:

- `cargo fmt --all --check`: 통과
- workspace clippy `-D warnings`: 통과
- `cargo test --workspace`: **2,656 passed, 0 failed, 5 ignored**
- `wirecheck --frames`(엔티티 패킷 200개를 실제 바닐라 26.3 코덱으로 디코드): `ok=200 bad=0`
- 400봇 still/view10 교차 A/B(플래그·할당자·로케이터): §2.4
- 800봇 벤치마크는 `aa2e119a` 시점 값(§2.2)이며 이후 다시 재지 않았다.

**아직 안 한 것:**

- 라이브 서버 `wirecheck`. 서버가 `eula.txt`의 `eula=true`를 요구하며, 에이전트가 대신
  동의하지 않았다. 직접 설정한 뒤 `python3 tools/wirecheck/run.py`를 돌리면 된다.
- 실제 Minecraft 26.3 클라이언트 접속/시각 검증. [`docs/manual-checklist.md`](../manual-checklist.md)는
  여전히 수동이다.
- Windows GUI/Tauri, Windows ZIP/NSIS 확인.
- Folia/Paper/Leaf/Purpur/Pumpkin과의 5종 재대결. jar와 Java 25 월드 구성이 저장소에 없다.

## 4. 다음 작업 우선순위

### P0 — 전체 스위트 확인 (완료: `036522d4`에서 2,656 passed / 0 failed)

```sh
source tools/env.sh
cargo test --workspace
```

새 변경 뒤에는 다시 돌릴 것. Java/플러그인 fixture가 필요한 경우
[`docs/handoff/2026-11-12-verification-and-local-followups.md`](2026-11-12-verification-and-local-followups.md)의
로컬 셋업 절을 참고하되, 그 문서의 플러그인 API 내용은 역사 문서로 취급한다.

### P1 — `survival_tick` self time 분해

- 현재 남은 약 34.5 us/player의 self time을 먼저 프로파일링한다.
- 갑옷을 입은 플레이어는 여전히 매 틱 스캔한다. `PlayerInventory::revision` 기반 캐시는
  후보지만, **프로파일로 이 경로가 실제 병목임을 확인한 뒤** 구현한다.
- 캐시를 넣는다면 갑옷 장착/해제, 내구도 파괴, region split/merge, 재접속을 테스트한다.
- 수정 후 반드시 400봇과 800봇 still/view10을 다시 측정한다.

### P1 — 5종 비교 재실행

- 2026-11-25 비교는 Ferrite `5e76edd2` 기준이고, 현재 `main`은 그 이후의 게임플레이/성능
  변경을 포함한다. 메인 문서의 5종 표는 여전히 11-25 값을 유지한다.
- 재실행에는 Folia/Paper/Leaf/Purpur jar, Java 25, 각 서버의 `seed=0` 월드 구성이 필요하다.
  이 저장소에는 없다. 조건은 [`docs/perf/2026-11-25/README.md`](../perf/2026-11-25/README.md)에 있다.
- 새 Ferrite 단독 수치를 5종 표에 섞지 말 것. 비교 하네스가 다르다.

### P1 — 실제 클라이언트/Windows

- [`docs/manual-checklist.md`](../manual-checklist.md)를 실제 26.3 클라이언트로 수행한다.
- Windows GUI, ZIP/NSIS, `cfg(windows)` 시작 경로는 Linux에서 검증할 수 없다.

### P2 — 플러그인 region-aware 콜백

- `JvmThreadMode::RegionAware`는 아직 플레이스홀더다.
- 소유 리전으로 라우팅하는 콜백 큐 설계가 필요해 현재는 `LegacyMainThread`를 유지한다.
- 상세: [`docs/BACKLOG.md`](../BACKLOG.md) section 3.

## 5. 재현 명령

### 빌드/검사

```sh
source tools/env.sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`rust-toolchain.toml`은 Windows MSVC를 고정하지만 `tools/env.sh`가 이 환경을 맞춘다.
바닐라 데이터는 이미 `vanilla/26.3/generated/`에 있고 fixture world도 존재한다(확인됨).
재추출이 필요할 때만 `python tools/fetch_vanilla.py`를 Java 25로 실행한다. `vanilla/`는
gitignored이며 Mojang 코드/에셋을 커밋하면 안 된다.

### 800봇 still

```sh
source tools/env.sh
ulimit -n 65535
cargo build --release -p ferrite-server --example bots
BOTS_STILL=1 BOTS_SETTLE_SECS=10 BOTS_WALK_SECS=30 BOTS_VIEW=10 BOTS_STAGGER_MS=5 \
  target/release/examples/bots 800
```

### 800봇 walk / forceload

```sh
ulimit -n 65535
BOTS_STAGGER_MS=5 BOTS_FORCELOAD=20 BOTS_VIEW=2 \
  target/release/examples/bots 800
```

측정 전 `/proc/loadavg`를 확인한다. 이전 contended 실행은 load 21.5에서 100 ms대가 나왔다.
봇이 서버와 같은 프로세스에 있으므로 RSS/CPU에는 봇 클라이언트 800개가 포함된다. Java 서버
표와 직접 비교하면 안 된다.

## 6. 저장소 지도

| 경로 | 역할 |
|---|---|
| `crates/ferrite-server/src/game/region.rs` | 리전 틱, `survival_tick`, `refresh_attributes`, `drop_broken_blocks` |
| `crates/ferrite-server/examples/bots.rs` | 800봇 인프로세스 하네스 (`BOTS_STILL`, `BOTS_VIEW`, `BOTS_FORCELOAD`, `BOTS_STAGGER_MS`) |
| `crates/ferrite-protocol` | 패킷/프레임, protocol 777 |
| `crates/ferrite-region` | Folia 스타일 리전 스케줄러 |
| `crates/ferrite-net` | 연결, 암호화, 로그인/configuration/play 부트스트랩 |
| `docs/perf/2026-11-28/` | 회귀 분석, 전후 원자료 |
| `docs/BACKLOG.md` | 유일한 미해결 작업 목록 |
| `AGENTS.md` | 빌드·바닐라 데이터·크레이트 규칙 |

## 7. 함정

- **리전 소유권:** 다른 리전의 라이브 상태를 직접 읽거나 쓰지 않는다. 기존
  `Signal::EntityTransfer`, 플레이어 mailbox, `RegionData::{merge, split}`를 사용한다.
  전역 락이나 동기 크로스 리전 대기는 금지.
- **빈 갑옷 fast path를 되돌리지 말 것.** `survival_tick`/`refresh_attributes`에 갑옷 파생
  속성을 추가할 때는 빈 슬롯 스캔이 매 틱 돌지 않게 해야 한다.
- **`block_drops`는 틱당 1회 읽기.** `drop_broken_blocks`에서 플레이어별 `GameRules` 락을
  다시 잡으면 작은 비용이 800배로 늘어난다.
- **패킷 ID는 추측하지 말 것.** `vanilla/26.3/generated/reports/packets.json`을 읽는다.
- **의존성:** 크레이트 자체 `Cargo.toml`에 추가하고, 루트 workspace 의존성을 재구성하지 않는다.
- **커밋 금지:** `.orca/`, `haru-*.zip`, `vanilla/`, 실제 Mojang 코드/에셋.
- **문서 주장:** 이 저장소는 과거 수치가 많다. 새 수치를 쓸 때 날짜·커밋·하네스·부하 조건을
  함께 적고, 측정하지 않은 것을 통과로 쓰지 않는다.

## 8. 인수 체크리스트

- [ ] `git status --short`에 `.orca/`와 `haru-*.zip`만 있는지 확인
- [ ] `cargo test --workspace` 실행
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` 재확인
- [ ] 400봇 still/view10으로 회귀가 없는지 빠르게 확인
- [ ] [`docs/BACKLOG.md`](../BACKLOG.md) section 6의 성능 항목과 이 문서의 남은 작업 비교
- [ ] 실제 클라이언트가 필요한 항목은 [`docs/manual-checklist.md`](../manual-checklist.md)로 분리
