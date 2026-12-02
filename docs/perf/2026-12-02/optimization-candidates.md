# 남은 최적화 후보 분석 — net/protocol, server, world/light/region/entity

작성일: **2026-12-02**. 범위: `ferrite-net`/`ferrite-protocol`, `ferrite-server`,
`ferrite-world`/`ferrite-light`/`ferrite-fluid`/`ferrite-region`/`ferrite-entity`.
이 문서는 **조사만** 담당한다. 코드는 수정하지 않았다.

## 근거와 한계

- 소스 검토와 기존 계측을 사용했다. 새 벤치마크는 이번 패스에서 실행하지 않았다.
- 인용한 stage 수치는 `docs/perf/2026-12-01/README.md`의 400-bot `fixture` 686틱 합계다.
  `global-tick/entity-tracking` 1,327.7 ms, `region-tick/entities` 916.8 ms,
  `region-tick/track-entities` 462.2 ms, `region-tick/players` 400.5 ms,
  `gravity-redstone` 270.9 ms, `buttons-and-block-updates` 75.8 ms, `region-fluids` 16.4 ms.
- 파일:줄 번호는 작성 시점의 `main` 기준이며, 구현 시점에 달라질 수 있다.
- 예상 효과는 **측정값이 아니라 코드 근거에 따른 추정**이다. 구현자는 반드시 전/후 벤치를
  남겨야 한다.

## 이미 최적화된 것 (중복 구현 금지)

- `VarInt`/`VarLong` 1–2바이트 fast path, BMI2 경로, `VarInt::encode_slice_fast`.
- `FrameEncoder`의 TLS 재사용 compressor, `skip_incompressible`, `FrameDecoder::next_frame_ref`.
- `SharedFrame` 사전 압축 청크 fan-out, writer의 batch/`writev`/`spawn_blocking` offload.
- `encode_chunk_packet_into`의 중간 복사 없는 직접 append.
- `PalettedContainer`의 const-generic lane read/write와 `encode_network_into` reserve.
- `LightEngine`의 pending 비트마스크, 큐 프리사이즈, 엔진 재사용.
- `TrackScratch`, dense seen stamp, 청크별 visibility word, `ViewerGrid`.
- A* `PathScratch` single-probe relaxation, `collide_with_step` + 4-wide SIMD mask.
- region tick의 scratch 재사용과 hot path `FxMap`.

## 우선순위 요약

| 순위 | 영역 | 후보 | 핵심 위치 | 근거 | 예상 |
|---|---|---|---|---|---|
| P1 | server | `global-tick`의 UUID 맵 왕복 제거(슬롯 인덱스 pose 배열) | `game/global.rs` 1321–1400 | stage 1,327.7 ms, `last_poses` clear/extend + 플레이어당 2회 UUID 조회 | 중간 |
| P2 | server/entity | `tick_mobs`의 반복 전체 엔티티 스캔과 per-tick 컬렉션 제거 | `game/region.rs` `tick_mobs_with_owner_attacks` | stage 916.8 ms | 중간 |
| P3 | entity/server | 엔티티 pairing 패킷을 엔티티별로 캐시 | `ferrite-entity/src/tracker.rs` 444–573, 758 | 새 viewer마다 AddEntity/metadata/equipment 재인코딩 | 중간~높음 |
| P4 | server | `track_entities`의 viewer/outbound Vec 재사용 및 batch 복사 제거 | `game/region.rs` 19828–19843 | stage 462.2 ms, 틱마다 Vec 2개 + `pkts.to_vec()` | 낮음~중간 |
| P5 | server/world | random tick 섹션 목록을 청크에 캐시 | `game/random_tick.rs` 1736–1747 | held 청크마다 매 틱 전체 섹션 스캔 | 중간 |
| P6 | server | `chunks_tick`의 호출당 Vec 4개 재사용 | `game/region.rs` 2532–2640 | 청크 스트리밍 중 매 호출 할당 | 낮음~중간 |
| P7 | server | `refresh_attributes`를 inventory/effects revision으로 캐시 | `game/region.rs` 4580–4635 | 매 틱 feet/legs 인챈트 스캔 + `Vec` 생성 | 낮음~중간 |
| P8 | server | `tick_block_updates`/`pick_up_items` scratch 재사용 | `game/region.rs` 16674, `pick_up_items` | `changed`/`removed`/`sent` Vec per tick | 낮음 |
| P9 | net | `writev` 경로의 `Vec<&[u8]>` 재사용 | `ferrite-net/src/lib.rs` 1449–1459 | 배치마다 slice Vec 할당 | 낮음, 구현 쉬움 |
| P10 | light | `ChunkTable` 해시맵을 FxMap/샤딩으로 | `ferrite-light/src/pool.rs` 265–289 | publish마다 SipHash + 9개 뮤텍스 | 낮음(옵션 기능) |
| P11 | region | 토폴로지 변경 시 idle region 정렬 비용 확인 | `ferrite-region/src/lib.rs` 1045 | 머지/분할 시에만 발생 | 관찰 필요 |

## 상세

### P1. `global-tick/entity-tracking` — 슬롯 인덱스 pose 배열

`GlobalRegion::tick`은 매 틱 `remember_poses()`에서 `last_poses: FxMap<Uuid, TrackedPose>`를
`clear()`한 뒤 모든 플레이어를 다시 삽입하고, 같은 틱 안에서 플레이어마다
`self.player_slots[&p.uuid]`와 `self.last_poses.get(&p.uuid)`를 다시 조회한다
(`crates/ferrite-server/src/game/global.rs:1321–1400`). 이미 `slot` 개념과 dense
`visible` 배열이 있으므로, pose도 `Vec<TrackedPose>`(slot 인덱스)로 유지하고 UUID 맵은
join/leave에서만 쓰면 틱당 UUID 해시를 없앨 수 있다.

- 검증: 400-bot `fixture`의 `global-tick/entity-tracking` 전/후, `global-tick` 합계.
- 리스크: 슬롯 재사용/제거 시 stale pose 초기화. `full_scan` 경로와 hidden 플레이어 테스트 유지.

### P2. `region-tick/entities` — 한 번의 엔티티 스캔으로 합치기

`tick_mobs_with_owner_attacks`는 같은 틱에 엔티티 전체를 여러 번 순회한다.
Enderman/Piglin/Witch/Fox 플래그용 순회, fall distance 수집 순회, `keys` 복사 순회가
별도로 있고, `sleepers: HashSet`, `holder_positions: Vec`, `trading_traders()`,
`has_leashes()`도 매 틱 호출되고, leash가 있으면 `holder_positions`까지 만들어진다 (`crates/ferrite-server/src/game/region.rs`, 함수 시작
`tick_mobs_with_owner_attacks`). 한 번의 순회에서 플래그·falling·leash/trading 필요 여부를
모으고, `sleepers`/`holders`는 `Region` scratch로 재사용한다.

- 검증: 400-bot `fixture` `region-tick/entities`, 기존 AI/lease/trading 테스트.
- 리스크: 순회 순서에 의존하는 로직이 없는지 확인(현재는 수집만 한다).

### P3. pairing 패킷 캐시

`build_pairing_packets`는 viewer가 엔티티를 처음 볼 때마다 AddEntity, metadata,
attributes, effects, equipment, leash, passengers를 새로 인코딩해 `Arc<[u8]>`를 만든다
(`crates/ferrite-entity/src/tracker.rs:444–573`, 호출부 758). 400–800봇이 움직이면
start-tracking 이벤트가 많아 같은 엔티티의 패킷이 반복 생성된다. 엔티티별로 기본
pairing 패킷 목록을 캐시하고 metadata/equipment/attributes/vehicle revision이 바뀔 때만
무효화하면 된다. passengers/leash처럼 자주 바뀌는 부분은 별도 동적 패킷으로 분리한다.

- 검증: 새 pairing microbench(같은 엔티티를 N viewer가 처음 볼 때), `track-entities` stage.
- 리스크: 캐시 무효화 누락 시 클라이언트에 오래된 장비/메타데이터가 보인다. 기존
  `a_vehicle_sends_its_passengers_when_a_viewer_starts_tracking` 등 테스트 필수.

### P4. `track_entities` scratch

`track_entities`는 지역 틱마다 `viewers`와 `outbound_senders`를 새 `Vec`으로 만들고,
viewer별 batch를 `pkts.to_vec()`로 복사한다
(`crates/ferrite-server/src/game/region.rs:19828–19843`). 두 Vec은 `Region` scratch로
재사용하고, batch는 tracker가 소유한 재사용 버퍼에서 바로 `Outbound::Batch`로 넘길 수
있는지 검토한다. `pkts`가 tracker scratch를 빌린 슬라이스라면 Arc 포인터 복사만 하는
현재 비용은 작지만, viewer 수가 많을 때 할당이 누적된다.

- 검증: `region-tick/track-entities` stage, 400봇 fixture.

### P5. random tick 섹션 캐시

`ticking_sections`는 held 청크마다 `chunk.sections()` 전체를 순회하며
`is_randomly_ticking()`을 검사해 `Vec<i32>`를 만든다
(`crates/ferrite-server/src/game/random_tick.rs:1736–1747`). `Chunk`에 random-tick
섹션 비트마스크(또는 섹션 y 목록)를 두고 블록 수/상태가 바뀔 때만 갱신하면 매 틱
전체 섹션 스캔을 없앨 수 있다.

- 검증: 기존 random tick 테스트 + 새 microbench(청크 1개 × 1,000틱), region tick.
- 리스크: 섹션의 `is_randomly_ticking` 플래그가 블록 변경으로 바뀌는 경로를 모두
  무효화해야 한다. `Chunk::set_block`/`set_block_raw`/`recompute_heightmaps` 경로 확인.

### P6. `chunks_tick` Vec 재사용

`chunks_tick`은 호출마다 `chunks`, `sent_indices`, `sent`, `held`를 만든다
(`crates/ferrite-server/src/game/region.rs:2532–2640`). 큐가 빌 때까지 매 틱 호출되므로
`Player` 또는 `Region` scratch로 재사용할 수 있다. 청크 패킷 자체는 이미
`SharedFrame` 캐시라 복사가 없다.

- 검증: 청크 스트리밍 벤치(109 chunks/s대), 400봇 join/streaming.

### P7. `refresh_attributes` 캐시

`survival_tick`은 매 틱 `refresh_attributes()`를 호출하고, 이 함수는 feet/legs의
depth strider/swift sneak을 다시 읽고 `updates: Vec`을 만든다
(`crates/ferrite-server/src/game/region.rs:4580–4635`). `PlayerInventory::revision`과
effects revision이 바뀔 때만 재계산하면 빈 방어구/무변경 플레이어의 틱 비용이 줄어든다.
2026-11-28 보고서도 "armoured players용 revision 캐시"를 남은 작업으로 적고 있다.

- 검증: 400-bot `fixture` `region-tick/players`, 방어구/효과 변경 테스트.

### P8. block update / pickup scratch

`tick_block_updates`는 `changed`와 `removed`를, `pick_up_items`는 `sent`를 매 틱
새로 만든다 (`crates/ferrite-server/src/game/region.rs:16674` 및 `pick_up_items`).
`buttons-and-block-updates` stage는 75.8 ms로 작지만, 블록 변경이 많은 월드에서
할당이 누적된다. `Region` scratch로 재사용한다.

### P9. writer `writev` slice Vec

암호화되지 않은 연결에서 pre-framed body를 `writev`로 보낼 때
`let slices: Vec<&[u8]> = ...collect()`를 배치마다 만든다
(`crates/ferrite-net/src/lib.rs:1449–1459`). `write_loop_with`가 가진 재사용
`Vec<&[u8]>`를 `flush_bodies_with`에 넘기면 배치당 할당이 사라진다. 바이트 순서와
프레이밍은 그대로다.

- 검증: frame/writev microbench, 800봇 throughput.

### P10. light pool `ChunkTable`

`ChunkTable`은 `std::collections::HashMap<ChunkPos, Arc<ChunkCell>>`(기본 SipHash)를
전역 뮤텍스로 감싸고, `publish`마다 3×3 이웃의 9개 셀 뮤텍스를 잠근다
(`crates/ferrite-light/src/pool.rs:265–289`). `FxMap`으로 바꾸거나 샤딩하면 해시 비용이
줄지만, 9개 락 순서는 결정성/교착 방지 계약이므로 유지해야 한다. `--lighting-pool`이
opt-in이라 우선순위는 낮다.

- 검증: light pool 테스트(불일치 0)와 8-worker 벤치.

### P11. region 토폴로지 정렬

`apply_topology`는 merge 후보 idle region을 `sort_unstable()`한다
(`crates/ferrite-region/src/lib.rs:1045`). 청크 add의 fast path는 정렬을 건너뛰지만,
400–800봇 이동으로 add/remove가 잦으면 이 경로가 보일 수 있다. 먼저 계측으로 빈도를
확인하고, 필요하면 region id를 정렬된 상태로 유지한다.

## 확인했지만 후보가 약한 곳

- **`region-fluids` (16.4 ms)**: `RegionFluidWorld`가 2×2 direct-mapped `ChunkReadCache`와
  viewer별 batch update를 이미 사용한다. 현재 stage가 작아 우선순위가 낮다.
- **`ferrite-region` steady-state**: region tick은 `Scratch`를 재사용하고, hot path는
  `FxMap`이다. 남은 것은 토폴로지 변경 시의 정렬(P11) 정도다.
- **`ferrite-world` palette/chunk network**: const-generic lane read/write와
  `encode_chunk_packet_into`의 direct append가 이미 들어가 있다. 청크 패킷은
  `SharedFrame`으로 사전 압축·공유되므로 전송 경로의 큰 후보가 없다.

## 권장 구현 순서

1. P1, P2 (가장 큰 stage, 동작 불변).
2. P3 (join/이동 시 재인코딩 제거), P4.
3. P5 (알고리즘 캐시), P6, P7.
4. P8~P11 (작은 할당/옵션 기능)은 위 항목의 측정 후.

## 공통 검증

- `cargo test --workspace --release`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all -- --check`
- 400-bot `fixture`/`superflat` stage 표와 800-bot still/walk를 전/후로 비교한다.
- 프로토콜/월드 동작 불변: 기존 codec round-trip, tracker, worldgen oracle, wirecheck.
