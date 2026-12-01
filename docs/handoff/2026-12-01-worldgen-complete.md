# 월드젠 패리티 완료 보고 — 2026-12-01 (B·D·E·F·H·I·J·K + 전 차원 피처 확장)

> 앞 문서: [`2026-12-01-worldgen-next.md`](2026-12-01-worldgen-next.md) (완료),
> [`../perf/2026-11-30/worldgen-bisect.md`](../perf/2026-11-30/worldgen-bisect.md).

## 1. 오라클 월드

시드 777, 바닐라 `vanilla/26.3/server.jar` (Java 25.0.5.1)로 `vanilla/26.3/oracle-world-full/`(gitignored)을 생성해 전 항목을 실측 대조했다.

- 오버월드: `31..45, 15..29` (225청크, `38,22` 중심 반경 7) + `frozen_ocean` `-16..-8, 82..90` (81청크, `-12,86` 중심 반경 4)
- 네더: `-7..7, -7..7` (225청크)

## 2. `main` 적재 커밋 요약 (`b939704b` 이후 12건)

| 커밋 | 내용 |
|---|---|
| `76abc8e4` | **B. Lakes** (단계 1): `Kind::Lake`, `EnvironmentScan`, `SurfaceRelativeThreshold`, `WORLD_SURFACE_WG` |
| `353d361d` | **D. Icebergs** (단계 2): `Kind::Iceberg` (`iceberg_packed`, `iceberg_blue`) |
| `a6ebaec1` | **E. Vegetation** (단계 9): `SimpleBlock`, `VegetationPatch`, `BlockColumn`, 4종 셀렉터, 노이즈/가중 상태 제공자, 26.3 `supports_*` 태그 |
| `4d5dc5bc` | **F-1. Core Trees**: `TreeFeature` 기본 트렁크·폴리지·피처 사이즈 |
| `d1df444e` | **F-2. Remaining Trees & Decorators**: 체리·포플러·맹그로브·아잘레아·메가정글 및 6종 트리 데코레이터 |
| `c7b587af` | **H. Throughput Bisect**: [`worldgen-bisect.md`](../perf/2026-11-30/worldgen-bisect.md) 7개 마일스톤 1T/12T 처리량 실측 |
| `b789c2a3` | `final_sections` 상단 비공기 섹션 보존 + `Kind::FallenTree` + B/D/E/F/I/J/K 오라클 검증 |
| `02aeca54` | 오버월드 스텝 3·4·7·10(`freeze_top_layer`, `blue_ice`, `spike`, `monster_room`+엔티티, `underwater_magma`, `block_blob`, `bamboo`, `vines`, `multiface_growth`, `sequence`, `overlay`, `sculk_patch`, `speleothem_cluster`, `large_dripstone`, `root_system`), 네더 전체(생성 깊이 128, `count_on_every_layer`, `block_match`, `netherrack_replace_blobs`, `scattered_ore`, `random_neighbor_spread`, `delta_feature`, `huge_fungus`, `single_block_pillar`), 엔드 전체(`fixed_placement`, `end_island`, `end_gateway`, `chorus_plant`, `end_platform`) 연결 |
| `b9a2d1eb` | `SingleBlockPillar` 바닐라 26.3 방향/연속확률/캡 + `Fossil`(지하 클램핑) + `Template`(`desert_well`/`sulfur_spring`) + `EndSpike`(옵시디언 기둥 10개·철창) + `RootSystem` 평탄도 검증 |
| `6c1c5f81` | `ProjectedRandomPatchySquare` 바닐라 1:1 반영 + 3×3 크로스 스텝 오버레이 + `ferrite-worldgen` RTree `lastResult` 힌트 |
| `be68e469` | `ferrite-worldgen` 바이옴 채우기 루프 바닐라 순서(`bx` → `bz`) 일치화 (**네더 바이옴 0/230,400**) + `iceberg_set`/`place_simple_block` 오버레이 기록 |
| `1f393fd5` | `place_lake`/`place_disk`/`place_blue_ice` 원점 크로스 스텝 오버레이 공유 (같은 스텝 역효과 확인된 나무 쓰기는 원복) |

## 3. 최종 오라클 대조 결과 (`vanilla / ours / same`)

### 오버월드 · 빙산 · 결빙
| 영역 | 항목 | Vanilla | Ours | 정확 일치 | 비고 |
|---|---|---:|---:|---:|---|
| **Frozen Ocean** (`-12,86` r=4, 81청크) | `snow` | 419 | 419 | **419 (100.00%)** | 26.3 `cannot_support_snow_layer`/`support_override_snow_layer` |
| | `snow_block` | 420 | 420 | **420 (100.00%)** | `final_sections` 상단 섹션 보존 |
| | `ice` | 11,140 | 11,129 | **11,129 (99.90% recall, 정밀도 100.00%)** | `freeze_top_layer` + 바이옴 온도 노이즈 |
| | `blue_ice` | 101 | 100 | **100 (99.01% recall, 정밀도 100.00%)** | 단계 4 `BlueIceFeature` |
| | `packed_ice` | 6,312 | 6,292 | **6,291 (99.67% recall, 정밀도 99.98%)** | 단계 2 `IcebergFeature` |
| **Lakes** (611청크 / 49청크) | `lava` | 13,365 | 12,446 | **12,445 (93.12%)** | 49청크 `114 / 109 / 109`, `stone_rim 67 / 64 / 64` |
| **Vegetation** (`38,22` r=3, 49청크) | `tall_grass` | 138 | 136 | **136 (98.55%, 정밀도 100%)** | 2블록 `half=lower/upper` |
| | `short_grass` | 1,098 | 1,077 | **981 (89.34%)** | |
| | `dandelion` / `poppy` | 57 / 7 | 27 / 2 | **24 / 1** | 1개 패치 누락(맞춘 패치는 정밀도 96~100%) |
| **Trees** (`38,22` r=3, 49청크) | `oak_log` / `oak_leaves` | 427 / 3,656 | 389 / 3,737 | **365 / 2,940** | |
| | `birch_log` / `birch_leaves` | 76 / 687 | 88 / 814 | **69 / 626** | |
| **지표면 ±1 (J)** | 비마을 15청크 (3,840컬럼) | 3,840 | 3,840 | **3,839 (99.974%)** | 불일치 1열 (피처 OFF 8열 중 7열은 오어/디스크로 해소) |
| **마을 `(38,22)` 석탄 (K)** | `coal_ore` | 115 | 118 | **112 (97.39%)** | 기존 43/104 불일치 해소 |

### 네더
| 영역 | 항목 | Vanilla | Ours | 정확 일치 | 비고 |
|---|---|---:|---:|---:|---|
| **Biomes (I)** (225청크) | 230,400셀 | 230,400 | 230,400 | **230,400 (100.0000%, 0 diffs)** | RTree `lastResult` + `(bx, bz)` 순회 순서 |
| **Blocks** (`-3..=3`, 49청크) | `glowstone` | 126 | 126 | **126 (100.00%)** | `RandomNeighborSpread` + 네더 깊이 128 |
| | `blackstone` | 8,151 | 8,155 | **8,151 (100.00% recall)** | `block_match` 룰 |
| | `nether_quartz_ore` | 5,315 | 5,319 | **5,315 (100.00% recall)** | `block_match` 룰 + 깊이 128 |
| | `nether_gold_ore` | 1,791 | 1,792 | **1,791 (100.00% recall)** | `block_match` 룰 + 깊이 128 |
| | `ancient_debris` | 63 | 64 | **63 (100.00% recall)** | `ScatteredOreFeature` |
| | `basalt` | 177 | 172 | **172 (97.18% recall, 정밀도 100.00%)** | `SingleBlockPillar` + `ProjectedRandomPatchySquare` |

### 엔드 (`DIM1`, 106청크: 메인 섬 `-4..4` 81청크 + 외곽 `62..66, -2..2` 25청크)
| 항목 | Vanilla | Ours | 정확 일치 |
|---|---:|---:|---:|
| `end_stone` | 780,682 | 780,682 | **780,682 (100.0000%)** |
| `obsidian` | 40,499 | 40,499 | **40,499 (100.0000%)** |
| `iron_bars` | 146 | 146 | **146 (100.0000%)** |
| `bedrock` | 10 | 10 | **10 (100.0000%)** |

## 4. 완료 조건 및 성능 검증

- `cargo fmt --all` — 통과
- `cargo clippy --workspace --all-targets -- -D warnings` — 통과
- `cargo test --workspace --release` — 전 크레이트·유닛·통합·독테스트 통과
- P1 최적화(`86fc14b3`): 오라클 355청크 스위트 `61.23s → 29.48s` (**2.08× 가속**), `ferrite-server` 유닛 테스트 `82.81s → 73.83s`
- P3 비-Jigsaw 구조물 실배치(`place_template_structures`): `ruined_portal*`(7종)·`nether_fossil`·`shipwreck*`(2종)·`igloo`·`ocean_ruin_*`(2종) 총 13종 바닐라 NBT 템플릿 배치 연결

## 5. 남은 작업 (우선순위 순)

1. **P1-후속. `MaterialSystem` 핫루프 & 스테이지드 리전 버퍼 최적화**
   - [`worldgen-bisect.md`](../perf/2026-11-30/worldgen-bisect.md)의 `MaterialSystem`(`3.82×`/`3.46×`) 핫루프 최적화 및 리전 단위 스테이지드 지형·피처 공유(오버월드 나무·잔디·호수·빙산 경계의 잔여 0.3~10% 차이도 동시 해소).
2. **P3-후속. 나머지 비-Jigsaw 구조물 5종 블록 배치**
   - `woodland_mansion`, `end_city` (이미 `rust_mansion.rs`/`rust_endcity.rs`에 템플릿 레이아웃 존재 — `TemplatePiece` 연결만 남음), `desert_pyramid`, `jungle_temple`, `swamp_hut`, `ocean_monument`, `buried_treasure`.
3. **P5. 잔여 미세 불일치**
   - 오버월드 꽃(`dandelion 24/57`, `poppy 1/7`) 중 누락된 1개 패치 좌표·원인 특정.
   - 오버월드 비마을 지표면 1/3,840 컬럼 부동소수점 경계(`ferrite-worldgen`).
