# 작업 지시서 — 월드젠 바닐라 패리티 (2026-11-30)

> 참고 (2026-12-05): 아래에 나오는 `debug_*` 오라클 하네스는 `rust_gen.rs`에서 삭제되었다.
> 수치는 이력이며 실행 가능한 검사가 아니다.

> 이 문서는 워커에게 넘길 작업 A~K의 지시서다. 현황과 수치는
> [`2026-11-30-worldgen-parity.md`](2026-11-30-worldgen-parity.md), 불일치 근거는
> [`../worldgen-parity-2026-11-29.md`](../worldgen-parity-2026-11-29.md)에 있다.
> 코디네이터가 직접 하는 3개(동굴 전반 정확도, 석탄 광맥 난수 추적, 리전 단위 지형 캐시)는
> **여기 없다.** 그 3개와 겹치는 파일은 건드리지 않는다(아래 "건드리지 말 것").

## 공통 규칙

- 저장소 `/home/ubuntu/ferrite/ferrite-mc`, 브랜치 `main`. 환경은 `source tools/env.sh`.
- 작업 범위는 `crates/ferrite-server` 안이다(`ferrite-worldgen`, `ferrite-world` 등은 수정 전에 코디네이터에게 묻는다. `AGENTS.md`의 범위 규칙).
- **Mojang 코드와 에셋을 커밋하지 않는다.** 바닐라 데이터는 `vanilla/26.3/generated/`(gitignore)를 읽는다. 디컴파일 소스는 스크래치패드에만 두고 저장소에 넣지 않는다.
- 새 코덱·피처에는 단위 테스트를, 버그 수정에는 회귀 테스트를 붙인다.
- 완료 조건(전부): `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --release` 통과. 커밋 메시지 끝에
  `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. `main`에 푸시.
- 결과 보고: 오라클 대비 일치 수(분자/분모), 바꾼 파일, 남은 불일치. **"완료"는 수치로 증명된 것에만 쓴다.** 일치율이 100%가 아니면 그 수치를 그대로 적는다.
- 정직 원칙: 안 맞는 것을 근사로 덮지 않는다. 난수 순서를 맞추지 못한 피처는 `exact_*` 플래그 뒤에 두고 문서에 "근사"로 남긴다.

## 오라클 월드 (먼저 읽을 것)

- 시드 777 바닐라 서버의 `region/*.mca`를 대조 기준으로 쓴다. 지금은 코디네이터 스크래치패드(`vs_ow`, `vs_sh1`)에만 있고 저장소에는 없다. 작업 G가 이것을 만든다. 필요하면 코디네이터에게 경로를 요청한다.
- 테스트는 `#[ignore]` + 환경변수로 돌린다. 예: 광석 비교

  ```sh
  FERRITE_OVERWORLD_REGIONS=<region/*.mca 경로들을 쉼표로 이은 것> ORE_CHUNK=38,22 ORE_RADIUS=3 \
    cargo test --release -p ferrite-server debug_ore_blocks -- --ignored --nocapture
  ```

  출력은 종류별 `vanilla / ours / same` 개수다. 새 피처마다 같은 모양의 `debug_*` 테스트를 만들고, 비교 대상 블록 이름 집합과 일치 수를 출력한다.

## 건드리지 말 것 (코디네이터 작업과 충돌)

- `crates/ferrite-worldgen/src/{aquifer,carver,chunk_gen,density,biome}.rs`
- `crates/ferrite-server/src/game/rust_gen.rs`의 `terrain_of`, `Terrain`, `OreHost`, `remember_terrain`, `prebuilt`, `floors` 캐시. 피처 단계를 호출하는 한 줄(`ores.apply(...)`)을 바꿔야 하면 코디네이터에게 묻는다.
- 지형·동굴 코드를 고쳐야 하는 결론이 나오면 고치지 말고 보고한다.

## 엔진 사용법 (A~F 공통)

`crates/ferrite-server/src/game/rust_ore_features.rs`가 피처 엔진이다.

1. `OreFeatures::load`가 `data/minecraft/worldgen/placed_feature/*.json`과 바이옴별 피처 목록을 읽는다.
   `FeatureSorter`가 바닐라와 같은 순서로 (단계, 피처) 인덱스를 정한다. 이 인덱스가 난수 시드다
   (`decoration_seed + index + 10000 * step`).
2. 피처 하나는 `Entry { index, modifiers, kind, biomes }`. `kind`에 새 피처 타입을 추가한다(현재 `Ore`, `Disk`).
3. 난수는 반드시 `WorldgenRandom`을 쓴다. 모든 호출이 `next(bits)`(xoroshiro `nextLong`의 상위 비트) 위에 쌓인다.
   `nextInt(bound)`, `nextFloat`, `nextDouble`의 정확한 정의는 `WorldgenRandom` 구현과 단위 테스트를 따른다. **xoroshiro 자체의 메서드를 직접 쓰면 위치가 2.5%밖에 안 맞는다**(이미 겪은 실수).
4. 배치 수정자는 `Modifier`(`Count`, `InSquare`, `HeightRange`, `Biome`, `Rarity`, `OceanFloor`, `Offset`, `Filter`)에 있다. 새 수정자는 enum에 추가하고 JSON 파싱 테스트를 쓴다.
5. 세계 접근은 `Host` 트레이트(`block`, `ocean_floor`, `biome`)로만 한다. 이웃 청크 쓰기는 3×3 이웃에 걸쳐 일어나므로 청크 경계를 넘는 쓰기를 지원해야 한다.
6. 단계 번호: `underground_ores`=6. 나머지 단계 번호는 `data/minecraft/worldgen/...` 단계 이름 순서(`raw_generation`, `lakes`, `local_modifications`, `underground_structures`, `surface_structures`, `strongholds`, `underground_ores`, `underground_decoration`, `fluid_springs`, `vegetal_decoration`, `top_layer_modification`)를 따른다. `rust_stronghold_blocks.rs`가 `decoration_random(.., STEP=4)`로 스트롱홀드를 시드하는 방식이 단계 번호 사용의 예다.
7. 현재 `rust_decorate.rs`의 근사 구현이 이 단계들을 대신하고 있다. 정확한 피처를 켜면 같은 단계의 근사 코드는 `exact_*` 플래그로 끄고(광석은 `DecorateSpec.exact_ores`), 중복 생성되지 않게 한다. 플래그를 꺼도 다른 단계(식생, 던전)는 남아 있어야 한다. 이전에 광석 근사를 끄다가 식생·던전까지 꺼서 테스트가 깨진 적이 있다.

## 작업 목록

### G. 오라클 월드 재생성 도구 (먼저)

- 목적: 오라클 월드를 저장소의 도구로 다시 만들 수 있게 한다. A~F가 이것에 의존한다.
- 할 일: `tools/make_oracle_world.py`(또는 `.sh`). 바닐라 26.3 서버 jar(`python tools/fetch_vanilla.py`가 받는 것)로 시드 777, `online-mode=false`, `view-distance` 적정, 특정 청크 범위를 `forceload`나 텔레포트로 생성시키고 정지한다. 결과 `region/*.mca` 경로를 출력한다. Java 25 필요(`AGENTS.md`의 `JAVA_HOME`).
- 완료 기준: 스크립트로 만든 월드에서 `debug_ore_blocks`가 기존과 같은 `ORE chunks 49 vanilla 179983` 근처 수치로 돌아간다. 오라클 월드 자체와 jar는 커밋하지 않는다(`.gitignore` 확인).

### A. 샘 `fluid_springs`

- 데이터: `placed_feature/spring_water.json`, `spring_lava.json`(+ 지하 변형). 피처 `minecraft:spring_feature`.
- 할 일: `Kind::Spring` 추가. 규칙(주변 6방향에서 돌 개수와 공기 개수 조건)은 `configured_feature`의 `rock_count`, `hole_count`, `requires_block_below`, `valid_blocks`를 읽어 구현한다. 단계는 `fluid_springs`(8번).
- 비교: 오라클 청크 영역에서 `water`, `lava` 소스 블록 중 지하(y<surface)의 위치와 개수 대조. 단계 순서상 `underground_ores`보다 뒤라서 이웃 광석 결과가 입력이다.

### B. 호수 `lakes`

- 데이터: `placed_feature/lake_lava_surface.json`, `lake_lava_underground.json`.
- 할 일: `Kind::Lake`. 바닐라 `LakeFeature`의 구멍 생성(난수로 만든 타원체 합)과 경계 채우기. 단계 `lakes`(1번). 호수는 구조물 뒤에 와야 한다.
- 비교: 호수 블록(`lava`, 가장자리 `stone` 등) 일치 수.

### C. 지오드 `amethyst_geode`

- 데이터: `placed_feature/amethyst_geode.json`, `configured_feature/amethyst_geode.json`.
- 할 일: `Kind::Geode`. `GeodeFeature`(분포 포인트, 층 두께, 크랙, 내부 장식). 단계 `underground_decoration`(7번).
- 비교: `amethyst_block`, `budding_amethyst`, `calcite`, `smooth_basalt`, `amethyst_cluster` 개수와 위치.

### D. 빙산 `iceberg_*`

- 데이터: `placed_feature/iceberg_packed.json`, `iceberg_blue.json`.
- 할 일: `Kind::Iceberg`. `IcebergFeature`(모양 난수, 수면 위·아래 분리). 단계 번호는 위 목록 순서(0부터)로 `local_modifications`=2이다. 피처가 실제로 들어 있는 바이옴 JSON의 단계 배열 위치로 확인한다.
- 비교: 얼음 계열 블록 개수. 오라클에 빙산 바이옴이 없으면 먼저 G에서 해당 바이옴 청크를 포함시키거나, 결과를 "오라클 없음, 단위 테스트만"으로 적는다.

### E. 식생 패치와 꽃·풀

- 데이터: `placed_feature/patch_*.json`, `flower_*.json`, `grass_*`, `vegetation_patch`, `random_patch`, `simple_block`, `no_bonemeal_flower`.
- 할 일: `Kind::RandomPatch`, `Kind::SimpleBlock`, `Kind::VegetationPatch` 등. 현재 `rust_decorate.rs`의 근사 식생을 `exact_vegetation` 플래그로 끈다. 단계 `vegetal_decoration`(9번).
- 비교: `short_grass`, `tall_grass`, `dandelion` 등 식생 블록의 위치·개수. 지표 높이 입력은 `ocean_floor`/`world_surface` 높이맵 규칙을 따른다(`OCEAN_FLOOR_WG` 술어를 이미 구현해 두었다).
- 주의: 나무가 같은 단계에 있다. 나무 피처(F)와 같은 `vegetal_decoration` 안에서 `FeatureSorter` 순서가 섞이므로, E 단독으로 일치율이 100%가 되지 않을 수 있다. 그때는 나무 칸을 비교에서 제외한 수치와 포함한 수치를 둘 다 적는다.

### F. 나무 (E 뒤에)

- 데이터: `configured_feature/oak.json`, `birch.json`, `spruce.json`, `fancy_oak.json` 등, `placed_feature/trees_*.json`.
- 할 일: `Kind::Tree`. 줄기 배치기(`straight_trunk_placer`, `forking`, `giant`, `fancy`), 잎 배치기(`blob`, `spruce`, `pine`, `acacia`…), 장식(`vine`, `beehive`, `cocoa`, `leave_vine`). 가장 큰 작업이므로 바이옴에서 흔한 것(oak, birch, spruce, fancy_oak)부터 쪼개서 푸시한다. 한 번에 다 하지 않는다.
- 비교: `oak_log`, `oak_leaves` 등의 개수와 위치. 일치율을 피처 종류별로 적는다.

### H. 처리량 분해 재측정

- 목적: "2026-11-27 대비 오버월드 약 16배 느림"의 원인을 커밋 단위로 확정한다. 현재 분해(2.8 → 7.7 → 21.7 → 37.1 ms/chunk)는 서로 다른 날의 측정을 이은 것이다.
- 할 일: 2026-11-27 이후 월드젠에 영향을 준 커밋마다 `git worktree`로 체크아웃해 같은 조건(`worldgen_bench`, 같은 머신, 같은 청크 범위)에서 1스레드와 12스레드를 잰다. 표(커밋, 요약, 1T chunks/s, 12T chunks/s, 직전 대비 배율)를 `docs/perf/2026-11-30/worldgen-bisect.md`에 쓴다. 코드 수정은 하지 않는다.
- 완료 기준: 가장 큰 증가 구간 3개를 이름으로 지목한다.

### I. 네더 바이옴 동점 23건

- 배경: 바닐라 RTree의 `lastResult`가 스레드 로컬이라 동점일 때 결과가 비결정적이다.
- 할 일: 동점이 되는 위치 23건을 목록으로 뽑고(`debug_nether_*` 테스트가 이미 있다), 각각 우리의 선택과 오라클의 선택을 적는다. "항상 앞 후보", "항상 뒤 후보" 등 결정적 규칙을 하나씩 시험해 오라클과 더 많이 맞는 규칙을 고른다. 규칙을 코드에 반영할 때는 `ferrite-worldgen` 수정이므로 **먼저 코디네이터에게 보고**한다. 반영 전에는 문서화만 한다.
- 완료 기준: 규칙별 일치 수 표와 "맞출 수 없음/규칙 X가 가장 낫다"는 결론.

### J. 지형 표면 ±1열 확인

- 목적: 청크당 일부 열이 ±1 다른 것이 진짜 지형 오차인지 확정한다. 지금은 표면의 디스크·광맥 때문에 구분이 안 된다.
- 할 일: 비교 테스트에서 `underground_ores`/디스크 단계를 끈 상태(`exact_ores=false` 경로 또는 신규 플래그)와 바닐라 지표 최상단 자연 블록(`top_stone_columns`가 쓰는 집합)을 비교해, 불일치 열의 개수와 위치를 청크별로 출력한다.
- 완료 기준: "진짜 지형 오차 N열 / 피처에 의한 것 M열". 지형 오차가 있으면 고치지 말고 위치 목록을 코디네이터에게 보고한다.

### K. 마을 청크 38,22의 석탄 (43/104)

- 선행: 코디네이터의 동굴 정확도 작업이 끝난 뒤에 한다. 먼저 `debug_ore_blocks`로 현재 수치를 다시 잰다.
- 할 일: 마을 조각이 광석 대상 블록을 덮는 방식을 조사한다. 후보: 마을 블록이 `stone`을 대체하는 높이, 마을 구조물이 청크의 높이맵에 반영되는 시점(출발 청크 기준 `built_floors`), 구조물 엔티티·덮개.
- 완료 기준: 원인 하나를 수치(예: 43/104 → n/104)로 증명하거나, "원인 불명, 시도한 가설 목록"을 문서에 남긴다.

## 실행 순서와 의존

`G` → (`A`, `B`, `C`, `D`, `E`는 병렬) → `F`(E 뒤). `H`, `I`, `J`는 서로 독립이라 언제든 병렬. `K`는 코디네이터의 동굴 작업 뒤.
한 워커가 여러 개를 하면 G, E, F, A, B, C, D 순서로 한다.

## 보고 양식

```
작업: <ID와 이름>
커밋: <해시>
오라클 대비: <종류별 vanilla / ours / same>
바꾼 파일: <목록>
남은 불일치: <수치와 알려진 원인, 모르면 모른다고>
테스트: fmt / clippy / cargo test --workspace --release 결과
```
