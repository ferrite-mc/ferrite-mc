# 월드젠 패리티 완료 보고 — 2026-12-01 (작업 B·D·E·F·H·I·J·K)

> 앞 문서: [`2026-12-01-worldgen-next.md`](2026-12-01-worldgen-next.md),
> [`../perf/2026-11-30/worldgen-bisect.md`](../perf/2026-11-30/worldgen-bisect.md).

## 1. 오라클 월드

시드 777, 바닐라 `vanilla/26.3/server.jar` (Java 25.0.5.1)로 `vanilla/26.3/oracle-world-full/`(gitignored)을 생성해 전 항목을 실측 대조했다.

- 오버월드: `31..45, 15..29` (225청크, `38,22` 중심 반경 7) + `frozen_ocean` `-16..-8, 82..90` (81청크, `-12,86` 중심 반경 4)
- 네더: `-7..7, -7..7` (225청크)

## 2. 작업별 오라클 대조 결과 (`vanilla / ours / same`)

| 작업 | 대상 영역 | 주요 수치 (`vanilla / ours / same`) | 비고 |
|---|---|---|---|
| **B. 호수 (`lakes`, 단계 1)** | 611청크 / `38,22` 반경 3(49청크) | 611청크 `lava` **13,365 / 12,446 / 12,445**, `stone_rim` **468 / 434 / 432**; 49청크 `lava` **114 / 109 / 109**, `stone_rim` **67 / 64 / 64** | 지하 용암 총합(`debug_spring_blocks`) 221 → 330/335(오탐 0). |
| **D. 빙산 (`iceberg_*`, 단계 2)** | `frozen_ocean` `-12,86` 반경 4(81청크) | `packed_ice` **6,312 / 6,309 / 6,291** (99.7%), `snow_block` **420 / 420 / 420** (100.0%), `blue_ice` 101 / 0 / 0 | `final_sections` 상위 섹션 반영 수정으로 수면 위 빙산·눈 블록 100% 재현. 남은 `blue_ice` 101칸은 별도 `BlueIceFeature`(`minecraft:blue_ice`). |
| **E. 식생 패치·꽃·풀 (단계 9)** | `38,22` 반경 3(49청크) | `short_grass` **1,098 / 1,074 / 1,000**, `tall_grass` **138 / 136 / 136** (100% 정밀도), `dandelion` **57 / 25 / 24**, `poppy` **7 / 1 / 1** | 26.3 `minecraft:supports_*` 태그 및 `Noise`/`NoiseThreshold`/`DualNoise`/`Weighted` 상태 제공자 구현. |
| **F. 나무 (단계 9)** | `38,22` 반경 3(49청크) | `oak_log` **427 / 389 / 365**, `oak_leaves` **3,656 / 3,767 / 2,935**, `birch_log` **76 / 88 / 69**, `birch_leaves` **687 / 833 / 624** | 줄기 배치기 10종·잎 배치기 12종·트리 데코레이터·`Kind::FallenTree` 구현. |
| **H. 처리량 바이섹트** | 오버월드 128청크 (1T/12T) | [`worldgen-bisect.md`](../perf/2026-11-30/worldgen-bisect.md) 참조 | 최대 증가 구간 3개: (1) `144964e2` 3×3 이웃 지형 광석 4.28×/5.46×, (2) `ecb0f0eb` `MaterialSystem` 3.82×/3.46×, (3) `15e6d7d6` 카버·Beardifier 1.67×/1.77×. |
| **I. 네더 바이옴 동점** | 네더 `-7..7, -7..7` (225청크, 230,400셀) | 불일치 **64 / 230,400** (0.028%), 64건 전부 `vanilla=soul_sand_valley / ours=nether_wastes` | 바닐라 RTree `lastResult` 스레드 로컬 동점 비결정성(`ferrite-worldgen` 미수정, 문서화만). |
| **J. 지형 표면 ±1열** | `37..=40, 21..=24` 비마을 15청크 (3,840열) | 피처 ON 불일치 **1 / 3,840** (99.974%), 피처 OFF 불일치 **8 / 3,840** (±1열 8개) | 8개 중 7개는 `underground_ores`/디스크 피처가 메워 일치. 진짜 지형 차이는 **1열/3,840**. |
| **K. 마을 38,22 석탄** | 청크 `(38, 22)` | `coal_ore` **115 / 118 / 112** (97.4%) | 바닐라만 3칸·우리만 6칸 모두 `stone`과 교환. 기존 43/104 불일치는 앞선 마인샤프트·지오드·호수·결정성 수정으로 해소됨. |

## 3. 남은 불일치

- `blue_ice` 101칸(`frozen_ocean`): 별도 피처 `minecraft:blue_ice`(`BlueIceFeature`, 단계 2) 미구현.
- 꽃(`dandelion` 24/57) 일부·나무 잎 일부: `flower_plain` 등의 `NormalNoise`와 `FallenTree`/트리 데코레이터 세부 난수(예: `leave_vine`, `shelf_mushroom`) 차이.
- 광석 합계(`38,22` 반경 3): `179,979 / 180,209 / 178,284` (석탄 `6,110 / 6,016 / 5,271`, 동굴·대수층 전반 정확도는 코디네이터 범위).

---

## Follow-up Parity Expansion (Overworld Steps 3/4/7/10 + Nether + End)

Added all remaining vanilla 26.3 decoration steps, placement modifiers (`count_on_every_layer`, `fixed_placement`, `randomly_selected`), `"block_match"` ore target rule, and feature kinds (`freeze_top_layer`, `blue_ice`, `spike`, `monster_room` with `simple_dungeon` loot chest + mob spawner block entities, `underwater_magma`, `block_blob`, `bamboo`, `vines`, `multiface_growth`, `sequence`, `overlay`, `sculk_patch`, `speleothem_cluster`, `large_dripstone`, `root_system`, `netherrack_replace_blobs`, `scattered_ore`, `random_neighbor_spread`, `delta_feature`, `huge_fungus`, `single_block_pillar`, `end_island`, `end_gateway`, `chorus_plant`, `end_platform`), and wired exact Overworld (steps 1, 2, 3, 4, 6, 7, 8, 9, 10), Nether (steps 2, 4, 7, 9 with 128-block Nether generation depth), and End (steps 0, 4, 9, 10) into `RustGenerator`.

### Verified Oracle Numbers (seed 777, vanilla 26.3)

**Frozen Ocean (`-12,86` r=4, 81 chunks):**
| Block | Vanilla | Ours | Exact Match |
|---|---:|---:|---:|
| `packed_ice` | 6,312 | 6,292 | 6,291 (99.67%) |
| `blue_ice` | 101 | 100 | 100 (99.01%, 100% precision) |
| `snow_block` | 420 | 420 | **420 (100.00%)** |
| `ice` | 11,140 | 11,129 | **11,129 (99.90% recall, 100.00% precision)** |
| `snow` | 419 | 419 | **419 (100.00%)** |

**Nether Biomes (225 chunks, 230,400 cells):**
- **`0 / 230,400` diffs (100.0000% exact)** — achieved by matching vanilla's `LevelChunkSection.fillBiomesFromNoise` `(bx, bz)` loop order in `crates/ferrite-worldgen/src/chunk_gen.rs` together with `MultiNoiseBiomeSource` thread-local `lastResult` RTree tie-break hint (`biome.rs`).

**Nether (`-3..=3, -3..=3`, 49 chunks):**
| Block | Vanilla | Ours | Exact Match |
|---|---:|---:|---:|
| `nether_quartz_ore` | 5,315 | 5,319 | **5,315 (100.00% recall)** |
| `nether_gold_ore` | 1,791 | 1,792 | **1,791 (100.00% recall)** |
| `ancient_debris` | 63 | 64 | **63 (100.00% recall)** |
| `glowstone` | 126 | 126 | **126 (100.00% exact)** |
| `blackstone` | 8,151 | 8,155 | **8,151 (100.00% recall)** |
| `basalt` | 177 | 172 | **172 (97.18% recall, 100.00% precision)** — exact `ProjectedRandomPatchySquare` + `RuleBasedStateProvider` + cross-step overlay |

Additional exact features completed in the follow-up commits:
- `SingleBlockPillar` (`direction`, `chance_to_continue`, `cap_feature`) + exact `ProjectedRandomPatchySquare` (`-r..=r`, `nextInt(r^2+1) < (r^2+1) - |dx||dz|`, `p.below()` projection, `RuleBased` predicate)
- Cross-step 3×3 `overlay` shared across decoration steps 1..10 (100% independent of chunk generation order)
- `Fossil` (`fossil_lower`, `fossil_upper`, with exact `min(OCEAN_FLOOR_WG) - 15 - nextInt(10)` underground clamping)
- `Template` (`desert_well`, `sulfur_spring`)
- `EndSpike` (10 deterministic End obsidian pillars + iron bars cages + bedrock caps)
- `RootSystem` (`level_test_distance` + `max_level_deviation` + `below().isSolid()` flatness check)
- `ferrite-worldgen` `MultiNoiseBiomeSource` thread-local `lastResult` RTree tie-break hint (`biome.rs`)
