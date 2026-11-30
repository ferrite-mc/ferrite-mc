# 인수인계서 — 2026-11-30 (월드젠 패리티)

> `2026-11-29-current-state.md`의 후속. 이 문서는 월드젠 바닐라 패리티 작업만 다룬다. 작업 큐는
> [`docs/BACKLOG.md`](../BACKLOG.md), 수치 근거는 [`docs/worldgen-parity-2026-11-29.md`](../worldgen-parity-2026-11-29.md).

## 1. 상태

- `main`은 푸시 완료. fmt, clippy `-D warnings`, `cargo test --workspace --release` 통과(`144964e2`).
- 목표 "바닐라와 완전 일치"는 **미완료**. 아래 §3이 남은 일 전부다.

## 2. 이번에 끝난 일

- `underground_ores` + 디스크 단계를 바닐라 방식으로 구현: `crates/ferrite-server/src/game/rust_ore_features.rs`
  (`FeatureSorter`, 배치 수정자, `WorldgenRandom`의 `next(bits)` 난수, 광석/디스크 피처).
  `rust_gen.rs`가 이웃 청크 지형(`terrain_of`, `floors` 캐시)과 BiomeManager 퍼지 줌을 제공.
- 오라클(시드 777 실서버) 대비: 광석 계열 블록 약 99.3%, 점토 디스크 13/13.
- 스트롱홀드 피처 인덱스 37 확인, 템플릿 엔티티 생성, `WorldgenRandom` 공용화.
- 월드젠 벤치 재측정과 README 정직화(`docs/bench-2026-11-30.md`).

## 3. 남은 불일치 (전부)

| 항목 | 수치/증상 | 알려진 것 |
|---|---|---|
| 석탄 | 5,364/6,050 | 광맥 통째로 밀린 출발 청크(40,18 / 37,17 / 36,19 주변). 바이옴·높이맵 순서는 원인 아님. 석탄의 공기 노출 버림 확률(0.5)이 이웃 블록을 읽으므로 동굴 공기 몇 칸 차이가 난수 1개를 바꾸는 것이 유력(미증명). |
| 동굴/대수층 | 오라클 청크 39,17에서 y -38~-34 물이 우리 쪽엔 공기(청크당 최대 수십 칸) | 대수층 유체 높이 차이로 보임. 위 석탄 가설의 후보 원인. |
| (동굴/대수층 상세) | 청크 39,17 z=1 단면: 바닐라는 y -34..-38에서 깊은 동굴 바닥 위에 물 1~4칸(x 8~15, 윗면이 -34→-38로 계단식), 우리는 같은 칸이 전부 공기 | 물 윗면이 계단형이라 대수층 격자 칸(16x12x16)별 유체 수위가 다른 것. 우리 `compute_fluid`/`compute_surface_level`(aquifer.rs) 구조는 바닐라와 같아 보이므로 `surface_level`(예비 지표)이나 floodedness 노이즈 입력 차이를 칸 단위로 출력해 비교해야 함. |
| 마을 청크 38,22 | 석탄 43/104 | 마을 블록이 광석 대상 블록을 덮는 부분 미조사. |
| 지형 표면 | 일부 열 ±1 | 디스크/광맥이 표면에 있어 지형 오차와 구분이 안 됨(`top_stone_columns`는 자연 블록만 봄). |
| 스트롱홀드 벽돌 변형 | 83% (361청크, 43,735블록 중 7,482 불일치; 상자 안에서 바닐라 `cave_air`인데 우리는 벽돌인 칸 1,267: stone 598 / mossy 342 / cracked 264 / infested 63; 벽돌 종류끼리 어긋난 칸이 약 5,800) | 바닐라는 구조물 상자 바깥 1~2칸이 `cave_air`. Beardifier·우리 카버로 설명 안 됨. `generateBox(skipAir)`의 난수 순서가 이 공기에 달림. |
| 나머지 장식 단계 | 근사 | 나무, 풀·꽃, 샘, 호수, 지오드, 빙산 등. `rust_decorate.rs`의 근사 구현이 아직 담당. |
| 네더 바이옴 동점 | 23건 | 바닐라 RTree `lastResult`가 스레드 로컬이라 비결정적. 맞출 수 없음. |
| 성능 | 오버월드 141 chunks/s @12T (이전 2,311) | 정확한 광석 단계가 이웃 지형을 다시 생성(바이옴 R-tree 조회 제거와 미리 만든 청크 재사용으로 94→141). 남은 비용은 표면 규칙의 바이옴 R-tree 검색과 공유 캐시. 리전 단위 지형 캐시가 필요. |

## 4. 다음 행동 (우선순위)

1. 대수층 유체/동굴 공기를 오라클과 대조(`debug_ore_blocks` 변형으로 청크별 공기·유체 diff 출력)하고 고친 뒤 석탄이 맞는지 확인.
2. 스트롱홀드 `cave_air` 원인 조사(`debug_stronghold_blocks`).
3. 나머지 장식 단계를 `rust_ore_features.rs` 엔진에 피처 타입 단위로 추가(나무, 풀부터).
4. 이웃 지형 캐시를 리전 단위로 바꿔 오버월드 처리량 회복.

## 5. 재현

```sh
source tools/env.sh
# 오라클 월드: 시드 777 바닐라 서버의 region/*.mca 를 쉼표로 이은 경로
FERRITE_OVERWORLD_REGIONS=<.mca,...> ORE_CHUNK=38,22 ORE_RADIUS=3 \
  cargo test --release -p ferrite-server debug_ore_blocks -- --ignored --nocapture
cargo run --release -p ferrite-server --example worldgen_bench
```

## 6. 함정

- 오라클 월드는 저장소에 없다(스크래치패드 `vs_ow`, `vs_sh1`). 바닐라 서버 jar로 새로 만들어야 한다.
- Mojang 디컴파일 소스는 커밋 금지. 이웃 청크 높이맵 순서를 바꿔도 결과가 같다(검증됨).
- 작업 트리의 `.orca/`, `haru-*.zip`은 저장소 산출물이 아니므로 커밋하지 않는다.
