# Mob goal audit: zombie, skeleton, creeper (2026-11-29)

First slice of the goal-by-goal parity work listed in `BACKLOG.md` section 2. It complements
`mob-ai-parity.md` (the 2026-11-14 audit) and supersedes nothing. The vanilla goal lists were read
from the locally extracted 26.3 server jar (`javap -c` of `registerGoals` / `addBehaviourGoals`);
only goal class names and priorities are recorded here, no Mojang code.

**Method and limits.** "Present" means Ferrite has code for the same behaviour, found by searching
`ferrite-entity` and `ferrite-server`. It does **not** mean the priorities, activation conditions or
timings match; those were not compared. Only the items marked **gap** were checked further.

## Zombie (`Zombie.registerGoals` + `addBehaviourGoals`; Husk, Drowned, ZombieVillager inherit)

| Priority | Vanilla goal | Ferrite |
|---:|---|---|
| 2 | `SpearUseGoal` (speeds, approach/in-range radii from the constructor) | **gap**: no charge/reposition/cooldown AI |
| 3 | `ZombieAttackGoal` | present |
| 4 | `ZombieAttackTurtleEggGoal` | present (`turtle.rs`, `region.rs` trampling) |
| 6 | `MoveThroughVillageGoal` | approximated: walks to the empty block beside a bell (`ai.rs`) |
| 7 | `WaterAvoidingRandomStrollGoal` | present |
| 8 | `LookAtPlayerGoal`, `RandomLookAroundGoal` | present (`ai.rs`) |
| target 1 | `HurtByTargetGoal` | present |
| target 2/3/3/5 | `NearestAttackableTargetGoal` for player, villager, iron golem, baby turtle | present (`ai.rs`, `mob.rs`, `turtle.rs`) |

The 26.3 `Zombie` also equips `minecraft:iron_spear` in its default equipment roll (the item id is
referenced in `populateDefaultEquipmentSlots`; the probability was not extracted). Ferrite only
references `iron_spear` in the kinetic-weapon data and tests (`combat.rs`), so spawned zombies never
carry one and the goal above has nothing to drive.

`ZombifiedPiglin` registers the same `SpearUseGoal`. Ferrite gives `Piglin` a `golden_spear` at spawn
(`mob.rs`) but has no spear AI for it either.

## Skeleton (`AbstractSkeleton.registerGoals`)

| Priority | Vanilla goal | Ferrite |
|---:|---|---|
| 2 | `RestrictSunGoal` | present (`sun.rs`) |
| 3 | `FleeSunGoal` | present (`avoid_sun`, shade seeking) |
| 3 | `AvoidEntityGoal` (wolves) | present (`ai.rs`) |
| 5 | `WaterAvoidingRandomStrollGoal` | present |
| 6 | `LookAtPlayerGoal`, `RandomLookAroundGoal` | present |
| target 1/2/3/3 | `HurtByTargetGoal`, `NearestAttackableTargetGoal` (player, iron golem, baby turtle) | present |

Bow shooting is not a registered goal in this list (it is added when the bow or melee goal is chosen
by equipment), so it is not tabulated here.

## Creeper (`Creeper.registerGoals`)

| Priority | Vanilla goal | Ferrite |
|---:|---|---|
| 1 | `FloatGoal` | not checked |
| 2 | `SwellGoal` | present (`creeper.rs` fuse) |
| 3 | `AvoidEntityGoal` x2 (ocelot, cat) | present (`creeper::flee_cat_direction`) |
| 4 | `MeleeAttackGoal` | present |
| 5 | `WaterAvoidingRandomStrollGoal` | present |
| 6 | `LookAtPlayerGoal`, `RandomLookAroundGoal` | present |
| target 1/2 | `NearestAttackableTargetGoal` (player), `HurtByTargetGoal` | present |

## Result

One verified gap in this slice: **spear use for Zombie-family mobs and Zombified Piglin**
(equipment roll plus `SpearUseGoal`). Everything else listed exists in some form; exact priority,
condition and timing parity is still unaudited. Next audit slices, by player impact: villager,
piglin/hoglin, witch, enderman, then the rest of `docs/mob-ai-parity.md`.

## Second slice: witch, enderman, villager, piglin, hoglin

Same method and limits as above (goal/behavior class names from the 26.3 jar; "found" means a
keyword search of `ferrite-entity` and `ferrite-server` hit the concept). **A concept not found by
that search may exist under another name, so every "not found" below needs confirmation in the
source before anyone implements it.**

### Witch (`Witch.registerGoals`)

Vanilla goals: `FloatGoal` (1), `RangedAttackGoal` (2), `WaterAvoidingRandomStrollGoal`,
`LookAtPlayerGoal`, `RandomLookAroundGoal`, targets `HurtByTargetGoal` (1),
`NearestHealableRaiderTargetGoal` and `NearestAttackableWitchTargetGoal` (their priorities sit in a
separate construction path and were not extracted). Ferrite: ranged attack, self-drinking, raider
healing and celebration are implemented (`mob-ai-parity.md`). No new gap found.

### Enderman (`Enderman.registerGoals`)

Vanilla: `FloatGoal` (0), `MeleeAttackGoal` (2), `WaterAvoidingRandomStrollGoal` (7),
`LookAtPlayerGoal` and `RandomLookAroundGoal` (8), `EndermanLeaveBlockGoal` (10),
`EndermanTakeBlockGoal` (11); targets `EndermanLookForPlayerGoal` (1), `HurtByTargetGoal` (2),
`NearestAttackableTargetGoal` (3), `ResetUniversalAngerTargetGoal` (4). Ferrite has the stare/freeze
logic, the carry loop (take/leave block) and universal-anger plumbing. No new gap found; priority
parity not compared.

### Villager (Brain, `VillagerGoalPackages`)

Behaviors the jar uses: `Swim`, `MoveToTargetSink`, `LookAtTargetSink`, `WorkAtPoi`,
`GoToPotentialJobSite`, `SleepInBed`, `HarvestFarmland`, `UseBonemeal`, `WorkAtComposter`,
`VillagerMakeLove`, `GiveGiftToHero`, `JumpOnBed`, `VillagerPanicTrigger`,
`CelebrateVillagersSurvivedRaid`, `TradeWithVillager`, `ShowTradesToPlayer`,
`LookAndFollowTradingPlayerSink`.

Found in Ferrite: job sites, sleeping in a bed, farm harvesting and bone meal, food sharing and
gossip, raid celebration. **Not found by search (confirm first):** villager breeding
(`VillagerMakeLove`), `WorkAtComposter`, `GiveGiftToHero`, `JumpOnBed`, `VillagerPanicTrigger`.

### Piglin and Hoglin (Brain)

`PiglinAi` uses `CrossbowAttack`, `SpearApproach`, `SpearAttack`, `SpearRetreat` among others.
`HoglinAi` uses `AnimalMakeLove`, `MoveToTargetSink`, `LookAtTargetSink`. Ferrite implements the
crossbow path, bartering, anger and zombification. **Not found:** the three piglin spear
behaviors (Ferrite only equips `golden_spear`), the same gap as the Zombie-family `SpearUseGoal`.

### Open items from this slice

1. Spear AI for Zombie-family, Zombified Piglin and Piglin (plus the iron-spear equipment roll).
2. Confirm and, if absent, implement the villager behaviors listed under "Not found".
3. Priority/timing parity of the goals that exist is still unaudited for every mob.
