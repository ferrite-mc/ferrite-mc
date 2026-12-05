# 인수인계 — 2026-12-01 (월드젠 패리티, 샘 이후) — [완료]

> 참고 (2026-12-05): 아래에 나오는 `debug_*` / `print_fortress_start` 오라클 하네스는
> `rust_gen.rs`에서 삭제되었다. 수치는 이력이며 실행 가능한 검사가 아니다.

> **상태: 본 문서의 작업 B·D·E·F·H·I·J·K 및 후속 전 차원 피처 확장이 모두 완료되었습니다.**
> 최신 오라클 수치와 남은 후속 작업(P1~P5)은 [`2026-12-01-worldgen-complete.md`](2026-12-01-worldgen-complete.md)를 참조하세요.

> 앞 문서: [`2026-11-30-worldgen-parity.md`](2026-11-30-worldgen-parity.md) (현황·수치),
> [`2026-11-30-worker-tasks.md`](2026-11-30-worker-tasks.md) (작업 A~K 지시서, `Freebuff` 워크트리에만 있음).
> 작업 큐는 [`../BACKLOG.md`](../BACKLOG.md).

## 1. 이번에 main에 들어간 것

| 커밋 | 내용 |
|---|---|
| `c47a07ff` | `fluid_springs`(단계 8) 정확 구현. `Kind::Spring`(`SpringFeature`: 위 공기 / 아래 유효 블록 / 4방향+아래의 rock·hole 개수, `features_cannot_replace`), `very_biased_to_bottom` 높이 제공자, `spring_state`(`falling`은 유동 속성이라 버리고 블록 기본 상태로), `OreFeatures` → `Features`(+단계 번호), `local_only`(샘은 시작 청크에서만 1블록 기록), `debug_spring_blocks`. |

이 작업은 원래 `Freebuff` 워크트리(`yxshadxw/Freebuff`)에 미커밋으로 있던 것을 지오드 이후 `main` 트리로 옮긴 것이다.
`main`의 `rust_gen.rs`에는 이미 지오드(`local_modifications`)·생성 순서 결정성 수정이 있으므로, 샘은 **광석 단계 뒤**에 같은 청크 블록 배열을 읽어 적용된다.

검증:

- `cargo test -p ferrite-server --lib -- game::rust_gen::ore_features` → 6개 통과(광석·지오드·샘 파서·높이 제공자·시드).
- `cargo clippy -p ferrite-server --all-targets -- -D warnings` 통과, `cargo fmt --all -- --check` 통과.
- 오라클 대조(38,22 반경 3, 49청크, `debug_spring_blocks`): 고립(샘 모양) 물 27/12/12, 용암 1/1/1(바닐라/우리/일치). **우리가 놓은 샘은 전부 바닐라와 같은 좌표**이고, 3×3×3 이웃이 완전히 같은 바닐라 샘 12개 중 11개를 재현했다. 남은 15개 물 샘은 주변 지형(동굴·대수층) 차이로 규칙을 만족하지 못한 것이라 구현 문제가 아니다.
- 지하 물 25,054/22,299/21,805, 용암 335/229/221.

보존해 둔 것: `main` 워크트리에 있던 **다른 초안**(`FLUID_SPRINGS_STEP`, `Height::VeryBiased`, `fluid_state`/`block_bitmap` 방식)은 버리지 않고
`git stash list`의 `wip: earlier fluid_springs draft (2026-12-01 07:05, kept before port)`에 들어 있다. 채택한 구현은 위 오라클 수치로 검증된 쪽이다.

## 2. 다음 작업 (권장 순서)

작업 지시서(`2026-11-30-worker-tasks.md`)의 남은 항목이다. 한 번에 하나씩, 수치로 증명하고 커밋한다.

1. **B. 호수 `lakes`** (단계 1) — `Kind::Lake`, `LakeFeature`의 타원체 합·경계 채우기. 비교: `lava`, 가장자리 `stone`.
2. **D. 빙산 `iceberg_*`** (단계 2) — `Kind::Iceberg`. 오라클에 `frozen_ocean`이 없으면 단위 테스트만 하고 그렇게 적는다.
3. **E. 식생 패치·꽃·풀** (단계 9) — `Kind::RandomPatch`/`SimpleBlock`/`VegetationPatch`, 기존 근사 식생을 `exact_vegetation` 뒤로.
4. **F. 나무** (E 뒤) — oak/birch/spruce/fancy부터 쪼개서.
5. **H·I·J** (독립, 언제든) — 처리량 커밋별 재측정 / 네더 바이옴 동점 23건 규칙 시험 / 지형 표면 ±1열 확정.
6. **K. 마을 38,22 석탄 (43/104)** — 동굴 전반 정확도 작업 뒤에.

`G`(오라클 월드 도구)와 `A`(샘), `C`(지오드)는 끝났다. 동굴 전반 정확도·석탄 난수 추적·리전 단위 지형 캐시는 코디네이터 담당이므로 건드리지 않는다.

## 3. 오라클 월드와 실행

오라클 월드(시드 777)는 저장소에 없다. 지금 이 머신에서는 `Freebuff` 워크트리에 있다:

```
/home/ubuntu/orca/workspaces/ferrite-mc/Freebuff/vanilla/26.3/oracle-world/world/dimensions/minecraft/overworld/region/*.mca
```

`main` 워크트리의 `vanilla`에는 `generated`만 있으므로, 오라클이 필요하면 위 경로를 그대로 넘기거나 심볼릭 링크한다.
다시 만들려면 `Freebuff` 워크트리의 `tools/make_oracle_world.py`를 쓴다(Java 25 필요).

```sh
source tools/env.sh
FERRITE_OVERWORLD_REGIONS=<r.1.0.mca 등 쉼표 구분> SPRING_CHUNK=38,22 SPRING_RADIUS=3 \
  cargo test -p ferrite-server --lib debug_spring_blocks -- --ignored --nocapture
```

## 4. 규칙

- 범위는 `crates/ferrite-server` 중심. `ferrite-worldgen`·`ferrite-world`를 고쳐야 하면 먼저 보고한다.
- Mojang 코드·에셋 커밋 금지. 디컴파일 소스는 스크래치패드에만.
- 완료 조건: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --release`.
- 근사로 덮지 않는다. 난수 순서를 못 맞춘 피처는 `exact_*` 플래그 뒤에 두고 문서에 "근사"로 남긴다.
- 커밋은 `main`에, 푸시는 하지 않는다(사용자 지시 전까지).
