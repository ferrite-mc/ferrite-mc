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
| 2 | `SpearUseGoal` (speeds, approach/in-range radii from the constructor) | present, simplified (`spear.rs`): approach, 237-tick charge, kinetic stab, 9..=11 block retreat |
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
gossip, raid celebration. **Confirmed missing** (checked in `villager.rs`, `region.rs`, `ai.rs`):
villager breeding (`VillagerMakeLove`; `villager.rs` says "breeding and gossip decay are not
modelled"), `WorkAtComposter` (the composter only maps to the farmer profession), `GiveGiftToHero`
(Hero of the Village only changes trade prices), `JumpOnBed` and `VillagerPanicTrigger` (no
fleeing from zombies).

### Piglin and Hoglin (Brain)

`PiglinAi` uses `CrossbowAttack`, `SpearApproach`, `SpearAttack`, `SpearRetreat` among others.
`HoglinAi` uses `AnimalMakeLove`, `MoveToTargetSink`, `LookAtTargetSink`. Ferrite implements the
crossbow path, bartering, anger and zombification. **Not found:** the three piglin spear
behaviors (Ferrite only equips `golden_spear`), the same gap as the Zombie-family `SpearUseGoal`.

### Open items from this slice

1. Spear AI for Zombie-family, Zombified Piglin and Piglin (plus the iron-spear equipment roll).
2. Implement the confirmed-missing villager behaviors (breeding, composter work, hero gifts, bed jumping, panic).
3. Priority/timing parity of the goals that exist is still unaudited for every mob.

### Spear AI: what is known so far (not implemented)

Extracted from the 26.3 jar so the next worker does not start from zero. **Not** implemented:
Ferrite has kinetic-weapon logic for players only (`combat.rs`), and the mob side needs a new
"using a spear" state in the mob attack path, which was judged too large to add without a design.

- `Zombie` and `ZombifiedPiglin` register `SpearUseGoal(mob, 1.0, 1.0, 10.0f, 2.0f)` at priority 2:
  charge speed modifier 1.0, reposition speed modifier 1.0, approach distance 10 (stored squared),
  target-in-range radius 2 (stored squared).
- Constants: reposition distance 6..=7, cooldown distance 9..=11, a `MAX_FLEEING_TIME` double.
- State object `SpearUseState`: `engageTime`, `fleeingTime`, `awayPos`, `done`, with
  `startEngagement(int)`, `tickAndCheckEngagement()` and `tickAndCheckFleeing()`; the engagement
  length comes from the held weapon's kinetic-weapon use duration (`getKineticWeaponUseDuration`).
- Methods to port: `canUse`, `ableToAttack`, `canContinueToUse`, `start`, `stop`, `tick`.
- Zombie equipment: the weapon roll that can put an `iron_spear` in the main hand is now
  implemented (`mob.rs`, test `zombie_family_weapon_roll_matches_vanilla_odds_and_inheritance`), so
  such zombies currently hold the spear but melee instead of charging. Piglins use three Brain
  behaviors instead (`SpearApproach`, `SpearAttack`, `SpearRetreat`).
- The `Mob.populateDefaultEquipmentSlots` armor roll is now implemented for the same three kinds
  (`mob::apply_default_armor`): probability `0.15 * special multiplier`, tier `nextInt(3)` plus
  three 0.1087 chances of +1, head -> chest -> legs -> feet with a stop chance of 0.1 on Hard and
  0.25 otherwise. **The 26.3 tier table is leather, copper, golden, chainmail, iron, diamond**
  (copper is new; older tables omit it). The multiplier comes from `spawn::special_multiplier`,
  a port of the jar's `DifficultyInstance.calculateDifficulty` / `getSpecialMultiplier`.
  Not modelled: armor enchantments (`populateDefaultEquipmentEnchantments`) and drop chances; the
  `Drowned` / `ZombifiedPiglin` overrides and skeleton-family armor were not audited.
- Bug found and fixed on the way: natural monster spawns went through `new_mob`, which assumes
  Hard, so every difficulty rolled the Hard-only 5% zombie weapon (and door breaking). The world
  difficulty now reaches `new_mob_with_difficulty`
  (`natural_monster_spawns_honor_the_hard_flag`).
- **Fixed:** `spawn::LocalDifficulty` now holds vanilla's effective difficulty
  (`spawn::effective_difficulty`, shared with `special_multiplier`). Following the jar, a patrol
  has `ceil(effective) + 1` members (`PatrolSpawner`) and each phantom candidate player must pass
  `isHarderThan(nextFloat * 3)` (`PhantomSpawner`); the phantom group size formula already matched.

### Spear AI: implemented (simplified)

`spear.rs` ports the goal as an approach / charge / stab / retreat state machine with the
constructor constants above, driven from the zombie-family chase arm in `ai.rs` for Zombie, Husk,
Drowned, ZombieVillager and ZombifiedPiglin holding a spear. Stab damage uses
`combat::kinetic_damage` with the measured horizontal speed. **Not ported:** the exact
reposition (6..=7) path logic and the vanilla navigation details, so timings are approximate.
Piglin: the jar's `SpearApproach` / `SpearAttack` / `SpearRetreat` track a `SPEAR_STATUS` memory
(APPROACH, CHARGING, then retreat) with `KINETIC_WEAPON` on the main hand as the gate; that maps
onto the same state machine, so `ai.rs::tick_spear` drives Piglin from it too.
Mobs honor only the duration window of the kinetic damage condition: its 4.6 blocks/s minimum
relative speed is above a walking mob's speed, so applying it would make mob spears never hit.
Villager: `VillagerPanicTrigger` is implemented (flee at 1.5x from zombie-family, illagers, vex,
ravager and zoglin within 8 blocks, `is_villager_threat`). **Still missing:** breeding
(`VillagerMakeLove`), `WorkAtComposter`, `GiveGiftToHero`, `JumpOnBed`. They need a villager food
inventory that `VillagerState` does not have (no field, no NBT persistence), so they were not
started; breeding in particular depends on it (willingness is food-based in vanilla).

### Villager behaviors: implemented

- `VillagerMakeLove` (`villager::tick_breeding`): `VillagerState` has no inventory of its own; the
  villager reuses the `PiglinInventory` slot on `EntityData` (`piglin_inventory`, now also saved
  and loaded for `Villager`). Villagers pick up bread, potato, carrot, beetroot, wheat and
  seeds (`wants_to_pick_up`). `Villager.canBreed` is ported (12 food points, awake adult, age 0;
  bread 4, potato/carrot/beetroot 1); two willing villagers within 5 blocks with a vacant bed in
  range eat 12 points, take the 6000-tick cooldown and produce a baby. Simplified: they do not walk
  to each other, `foodLevel` is not modelled, and the vacant-bed check can count a parent's own bed.
- `GiveGiftToHero` (`region::tick_hero_gifts`): a Hero of the Village within 5 blocks gets the
  profession, baby or unemployed gift table (`gameplay/hero_of_the_village/*`), then
  `600 + nextInt(6001)` ticks of cooldown. Checked every 20 ticks.
- `WorkAtComposter` (`region::tick_farmer_composters`): a working farmer at its composter bakes
  wheat into bread (`make_bread`), empties a ready composter into bone meal and composts up to ten
  seeds per visit, every 300 ticks.
- `JumpOnBed`: playing children walk to a vacant bed and bounce (`Activity::Play`).
- Not done: villager death drops of the inventory, farmers sharing food between villagers,
  farmland harvesting into the inventory, and the village-wide `foodLevel`.

### Third slice: goal lists read from the jar (not compared in detail)

- Blaze: attack, `MoveTowardsRestrictionGoal`, stroll, look, `HurtByTargetGoal`, target.
- Ghast: random float, look, shoot fireball, target. Phantom: attack strategy, sweep, circle,
  attack-player target.
- Vindicator: float, avoid entity, break door, `RaiderOpenDoorGoal`, `HoldGroundAttackGoal`,
  melee, three targets, **`VindicatorJohnnyAttackGoal`** (not found in Ferrite), stroll, look.
- Evoker: float, casting spell, two avoid-entity goals, summon/attack/wololo spells, stroll, look.
- Ravager: float, melee, stroll, look, hurt-by plus three target goals.
- Wolf: float, panic, sit, `WolfAvoidEntityGoal` (not found), leap, melee, follow owner, breed,
  stroll, `BegGoal`, look, owner-hurt targets, non-tame random targets (two), universal anger reset.
- Gaps found by keyword search (confirm before implementing): Johnny the vindicator, the raider
  `HoldGroundAttackGoal`, and the wolf's avoid goal for the mobs it flees from.

### Closed after the third slice

- `VindicatorJohnnyAttackGoal`: a vindicator named "Johnny" with no player target attacks the
  nearest living mob (`golem::nearest_living_mob`, `is_johnny`).
- `Raider$HoldGroundAttackGoal`: a hurt illager shouts and raiders within 8 blocks take the
  attacker (`mob::shout_to_raiders`). Vanilla also requires a raid; Ferrite does not store raid
  membership on the mob, so patrol members shout too.
- `WolfAvoidEntityGoal(Llama, 24, 1.5, 1.5)`: a wild wolf flees llamas, each one scaring it with
  probability `strength / 5`.
- Spear repositioning: the jar's `SpearUseGoal.tick` backs off to a point 6..=7 blocks away when
  the mob reaches the target while the spear is not ready; `SpearUse::reposition` does this.
- Villager death drops (the inventory) and `TradeWithVillager` food sharing (`share_food`, direct
  hand-over instead of a thrown stack).
- Still open: `foodLevel` and the hunger eating of villagers, farmland harvesting into the
  inventory, vanilla's exact spear pathing, and priority/timing parity of the existing goals.

### Closed after the villager food pass

- `Villager.foodLevel` (`VillagerState::food_level`, saved as `FoodLevel`): `canBreed` counts
  level plus inventory points, and breeding runs `eatAndDigestFood` (eat until 12, digest 12)
  (`villager::eat_until_full`).
- `HarvestFarmland`, simplified (`region::tick_farmer_harvest`): a working farmer breaks one
  mature wheat, carrot, potato or beetroot within six blocks every 100 ticks, keeps the drops
  (fixed counts, not the loot table) and replants from a seed in its inventory. It does not walk
  to the crop, and this path has no region-level test.
- Not done: vanilla's exact spear pathing and the priority/timing comparison of every mob's
  existing goals (only goal lists were read).

### Fourth slice: automated goal extraction and feature-keyword gaps

`tools/extract_goals.py <out.json>` reads `registerGoals`/`addBehaviourGoals` of every entity class
in the local 26.3 jar and writes `{class: [[priority, goal class], ...]}` (57 classes have the
method; only class names and priorities are kept, no Mojang code). It is a generator, not a
comparison: priorities were not checked against Ferrite's branch order.

A feature-keyword search of `ferrite-entity` and `ferrite-server` (zero hits means "no code with
that name", which is a lead, not proof) found these behaviors with **no Ferrite counterpart**:

- Silverfish `MergeWithStoneGoal` / `WakeUpFriendsGoal` (no infested-block handling at all).
- Panda roll, lie-on-back and sit goals; Dolphin treasure search and item play.
- Drowned `GoToWaterGoal`, `GoToBeachGoal`, `SwimUpGoal`: done (`drowned.rs`; daylight, no target; exact goal priorities against the other goals are unverified).
- Fox `SeekShelterGoal` and item search; raider `PathfindToRaidGoal` and village movement.
Hits exist for the rest (bee, cat, squid ink, strider lava, illusioner, shulker peek, schooling
fish, banner captains), but whether their timings match was not compared.

What was **not** done and why: none of the five gaps above was implemented in this pass. Silverfish
needs the infested block family plus a region-side block event, Panda and Dolphin need new
per-mob state and metadata, and the Drowned goals need water-aware pathing; each deserves its own
slice with the jar read first.

### Silverfish: implemented

`silverfish.rs` holds the host/infested pairs (`InfestedBlock`). A hurt silverfish waits 20 ticks,
then `MobEvent::SilverfishWake` breaks up to 8 infested blocks within 10x5x10 (each releases a
silverfish, or reverts to its host with `mob_griefing` off). An idle silverfish with `mob_griefing`
on tries one random neighbouring block each tick with probability 1/10 and, on a host block,
turns it infested and vanishes (`SilverfishMerge`). Breaking an infested block in survival without
Silk Touch releases a silverfish. Simplified: the wake-up scan takes the first blocks found in a
fixed order rather than vanilla's incremental per-tick scan, and the merge needs no idle
navigation check. Still open from the fourth slice: the one-by-one priority/timing comparison of the remaining mobs
(see below).

## Panda pose goals (`panda.rs`)

`PandaRollGoal`, `PandaLieOnBackGoal` and `PandaSitGoal` run from the synched flags byte, with
random genes drawn at spawn (`Gene.getRandom`). Sitting only happens with an item in the mouth.
Still open: the ground-item search of the sit goal, `canPerformAction` scared/eating checks, gene
inheritance from breeding parents, and persisting genes in NBT.

## Fox shelter and item search, Dolphin item play

- `fox.rs`: `SeekShelterGoal` (daylight under open sky: run to a covered spot within ±10/±3) and
  `FoxSearchForItemsGoal` (empty mouth, no target: 1/10 per tick, walk at 1.2 to the nearest
  pickable item within 8 and take one). Open: thunder and village checks for shelter, and the
  fox spitting out held items.
- `dolphin.rs`: pickup of a whole in-water stack and the `PlayWithItemsGoal` throw-back (40 tick
  pickup delay) through `MobEvent::ThrowItem`. Open: `DolphinSwimToTreasureGoal` (needs the
  structure locator and `gotFish` feeding) and the dolphin moving toward items.

## Raider `PathfindToRaidGoal` (`raid.rs`)

Raiders spawned by a raid remember the raid centre (`raid_home`, transient) and, with no target,
walk toward it in 15 block steps until within 24 blocks (stand-in for `isVillage`). Open:
`RaiderMoveThroughVillageGoal` (POI based, speed 1.05), recruiting nearby raiders, and keeping
raid membership across saves.

## Raider village walk and dolphin treasure

- `raid.rs::move_through_village` (`RaiderMoveThroughVillageGoal`, speed 1.05): inside the village
  a targetless raider walks between villagers within 48 blocks. There is no global POI table, so
  villager positions stand in for beds, bells and workstations; vanilla's visited list is not kept.
- `dolphin.rs` treasure goal: a fish sets `gotFish` (a baby grows instead); the region asks the
  world source for the nearest `#minecraft:dolphin_located` structure within 50 chunks and the
  dolphin swims there at 1.3 until within 4 blocks. No structure found clears `gotFish`. Open: the
  air supply check (`>= 100`), the stuck state and the entity-event particles.

## Spear pathing and a priority fix

- `spear.rs` now matches `SpearUseGoal`: the run-up triggers inside the target-in-range radius
  (squared 2.0) at any point of the charge, and retreat/run-up points walk `max(0, 9 - d)..max(1, 11 - d)`
  (run-up `6 - d..7 - d`) blocks straight away from the target. Open: the random scatter of
  `LandRandomPos.getPosAway`, the passenger `+2` distance and mount charge speed, and the
  navigation-done trigger.
- Priority fix: a burning wolf now panics (`TamableAnimalPanicGoal`, priority 1) instead of
  continuing an attack (`MeleeAttackGoal`, priority 5). Polar bears (melee 1, panic 1) and llamas
  (ranged 3, panic 3) tie, so they keep attacking.
- `tools/extract_goals.py` output was compared for the animal panic/breed/tempt order; those
  already agree. Every other mob's goal order still needs the same one-by-one comparison.

## Goal order compared against `extract_goals.py` (fifth pass)

Compared against Ferrite's chain order and found consistent: animal panic > breed > tempt (cow,
pig, sheep, chicken), raider `PathfindToRaid` (3) and `MoveThroughVillage` (4) above the
`LongDistancePatrolGoal` (4) formation walk (the patrol branch only runs when nothing is
`directed`), pillager/vindicator melee and crossbow only with a target, llama spit before panic
(equal priority, registered first), and the wolf fix above. Not compared one by one: the other
mobs in `goals.json` (rabbit, strider, parrot, cat/ocelot, iron golem, evoker spells, guardian,
phantom, shulker, vex, slime, blaze, ghast), so their relative order is unverified.

## Sixth pass: remaining mobs compared against `extract_goals.py` and `extract_goal_speeds.py`

`tools/extract_goal_speeds.py` now writes the speed modifier and range constants of every goal, so
the per-mob speeds below come from the jar rather than from memory.

Now matching 26.3:

- Rabbit (`RabbitAvoidEntityGoal`), strider (lava seeking and the shiver/cold flags), parrot
  (`FlyingMoveControl` climb, follow owner) and ocelot (trust, `OcelotAvoidEntityGoal`).
- Ghast `ShootFireballGoal`: needs 3D distance < 64 and line of sight; charge warns at 10, fires at
  20, then rests 40 more (60 ticks between shots); a lost target decays the charge by 1 per tick.
- Shulker `ShulkerAttackGoal`: first shot after 20 ticks, then `20 + nextInt(10) * 10`, range 20 in 3D.
- Guardian: beam after 80 ticks (elder 60); magic damage `1 + 2 (Hard) + 2 (elder)` on top of the
  attribute damage.
- Evoker spell goals: 20-tick warm-up, summon (hold 100, interval 340, gate `nextInt(8)+1 > nearby
  vex`) and fangs (hold 40, interval 100); the summon spawns 3 vex at `+-2` offsets with a
  `20 * (30 + nextInt(90))` tick life. `fangs.rs` is a real entity: bite at warm-up `-8`, gone after
  22 life ticks, event 4 starts the client animation; a close target gets a 5 + 8 ring, a far one a
  16-fang line. The evoker flees players inside 8 blocks (0.6, or 1.0 within 7) and stands still
  while casting. `SPELL_CASTING` carries the active spell.
- Vex: `VexChargeAttackGoal` (1 in 7 per tick, dash at the eyes, bite on contact, charging flag) and
  `limitedLifeTicks` starvation (1 damage a second once the life is spent).
- Phantom: circle 20-40 blocks above the target, sweep every 8-12 s, bite and return to the circle
  on contact, a bump or a hit.
- Slime and magma cube: `jumpDelay = nextInt(20) + 10` on the ground, divided by 3 while aggressive.
- Iron golem: `OfferFlowerGoal` (1 in 8000 in daylight, a villager within 6x2x6, 400 ticks, events
  11 and 34). Attack, target selection and hostile-mob defence were already in.
- Blaze: the `BlazeAttackGoal` step cycle, hover and fireball spread were already modelled.

## Seventh pass: the remaining items

- Cats (`cat.rs`): `CatRelaxOnOwnerGoal` (a sleeping owner within 10 blocks on a `#cats_can_lie_on`
  bed, the cat curls up beside them and, after 100 ticks of sleep and a 70 % roll, leaves
  `gameplay/cat_morning_gift` loot when they wake), `CatLieOnBlockGoal` (range 8, vertical 6, speed
  1.1, retry every 40 ticks) and `CatSitOnBlockGoal` (chest, lit furnace, bed head; speed 0.8,
  retry every 200..400 ticks). Players' `sit` orders always win. Wild cats hunt rabbits and baby
  turtles and ocelots hunt chickens (`OcelotAttackGoal`: 0.8 far, 1.33 between 2 and 4 blocks,
  0.6 inside 15; `LeapAtTargetGoal` 0.3); tamed cats do not hunt.
- Parrot `LandOnOwnersShoulderGoal`: touching its owner makes a tamed, standing, unleashed parrot ask
  the region to move onto a free shoulder (not for spectators or flying players).
- Shulker: peek goal (a 1 in 40 roll opens the shell for `20 + 2 * nextInt(20)` ticks, raw peek 100
  while a target is held), `ShulkerDefenseAttackGoal` (shoots hostile non-shulker mobs when no
  player is targeted) and no stroll.
- Evoker wololo: with no target and `mobGriefing`, a blue sheep within 16/4/16 turns red after a
  60-tick hold (warm-up 40, interval 140).
- Vex `CopyOwnerTargetGoal` (the vex adopts its evoker's target) and `VexRandomMoveGoal`; ghast
  `RandomFloatAroundGoal` also without a target.
- Iron golem `MoveBackToVillageGoal` and `GolemRandomStrollInVillageGoal`: villager positions stand in
  for the village points, 32-block village radius.
- Guardian: losing line of sight clears the target and it goes back to swimming (it has no chase
  goal); the elder curse now runs on its own 1200-tick cycle for every player within 50 blocks,
  with a random phase per elder.
- Phantom: the circle uses the vanilla radius (5..15), height, direction and angle re-rolls, and the
  ceiling/floor nudges.
- Dolphin: air supply (4800, drowning at -20, refilled by 4 in air), moistness (2400, dry-out damage),
  `BreathAirGoal` below 140 and `TryFindLiquidGoal`; the treasure goal needs air >= 100.
- Strider lava goal gives up after `nextInt(nextInt(1200) + 1200) + 1200` ticks.
- Spear retreat and run-up use the `getPosAway` scatter (`lerp(sqrt(nextDouble), lo, hi)` blocks,
  direction within 90 degrees of straight away).
- Raiders remember the last 15 points of interest they walked through.

### Eighth pass

- `AvoidEntityGoal` (skeleton vs wolf, evoker vs player, wolf vs llama, villager panic) keeps one
  scattered path: the angle (up to 90 degrees off straight away) is rolled when the flee starts,
  held for 40 ticks, then re-rolled, and cleared when the threat is out of range.
- Dolphin air (`Air`) and moistness (`Moistness`) are saved to and loaded from entity NBT.
- The iron golem's village uses the points of interest villagers have actually claimed (bed,
  workstation, meeting point) instead of raw villager positions.

- Iron golems also scan the blocks within 32 horizontally / 6 vertically every 200 ticks for any
  bed, workstation or bell (claimed or not), so unclaimed POIs count as a village.
- The Windows-only GUI code (`tauri_gui.rs`) was cross-checked with
  `cargo check -p ferrite-server --target x86_64-pc-windows-gnu` and compiles.

Known remaining differences: none tracked. The golem scan is local to the golem rather than a
world-wide POI table, which gives the same answer for the 32-block village test it is used for.

## Ninth pass: gaps outside the goal audit (inventory, not yet fixed)

Collected from `not modelled` / `simplified` / `approximated` notes in the code and docs plus a
spot check of spawning. Attributes (health, speed, damage, follow range) come straight from the
generated vanilla data, so they are not a gap.

### Simplified goal behaviour (known)
- Cat: bed lie-down uses a simplified facing offset; chest sit skips the open-count check.
- Golem village: local block scan plus claimed POIs instead of a world POI table.
- `AvoidEntityGoal`: one angle held for 40 ticks instead of a single computed path.
- Raid: per-difficulty raider counts are fixed groups, not the `RaiderType` tables; raid radius is a
  horizontal distance.
- Villager: claims are per region (two regions may claim one block near a border); profession work
  goals, sleeping pose and gossip decay/sharing are absent; breeding and trading are simplified;
  villager type is always plains; offers with `merchant_predicate` are skipped.
- Panda: scared, eating, item search and ground-item sit are absent.
- Fox: thunder and the village check are absent. Piglin: item-pickup behaviours, armour
  enchantments and drop chances. Creeper: flint ignition handled elsewhere.
- Turtle: 34-chunk loaded-area check approximated by the target chunk read.
- Enderman, dragon: perched phase timings are "as remembered", not checked against the jar.
- Sun-avoid door search looks one to two blocks ahead (`sun.rs`).
- Physics: bouncy blocks (slime) are not modelled; fishing bobber constants "as remembered";
  rain/sky/open-water checks absent; crit condition ignores climbing, water, blindness.

### Not compared at all
- Natural spawning has only the creature and monster categories. Ambient (bats), water creature
  (squid, cod, dolphin), underground water (glow squid), water ambient (tropical fish) and axolotl
  spawning and their mob caps are missing, as is spawn-cap tracking per category.
- Pathfinding is a bounded weighted A* (1.5 * h, at most 4096 expansions, 128 waypoints), not
  vanilla's `PathFinder`: node costs, `PathType` penalties (danger/damage blocks, cactus, fire),
  and the path-recompute cadence are not compared with the jar.
- Movement: `MoveControl`/`LookControl`/`JumpControl` smoothing (rotation limits per tick) is not
  checked against vanilla.
- Stale text: the villager header comment still says 16 waypoints; the pathfinder keeps 128.

## Tenth pass: comparison against the 26.3 jar (spawning, pathfinding, controls)

Vanilla values read with `javap -c` from `MobCategory`, `PathType`, `NaturalSpawner`,
`SpawnPlacements`, the per-entity `check*SpawnRules` methods, `MoveControl`, `LookControl`.
Everything below was fixed in the commits following this pass; the "still differs" list at
the end of each part is what remains.

### Spawning (`natural.rs`, `biome_spawns.rs`, `region.rs`)
| Item | Vanilla | Ferrite now |
|---|---|---|
| Categories and caps | monster 70, creature 10, ambient 15, axolotls 5, underground_water 5, water_creature 5, water_ambient 20 (per 17x17 chunks) | all seven, global cap per spawnable chunk count plus the local per-player cap (128 blocks) |
| Biome lists | `natural_mob_spawns` for every category, `spawn_costs` | all seven categories parsed; spawn cost potential field (`PotentialCalculator`) |
| Structures | `spawn_overrides` (swamp hut, fortress, monument, outpost, ancient city, trial chambers) | replace the biome list inside the structure's generator bounds |
| Attempts | every spawnable chunk, one random block per category and tick; creatures only on `gameTime % 400 == 0` | same |
| Cluster scatter | 3 clusters, `ceil(nextFloat*4)` steps, `nextInt(6)-nextInt(6)` offsets, group size from the entry, `maxSpawnClusterSize` | same (cluster size overrides: horses 6, fish 8, wolf 8, salmon 5, ghast/pillager 1) |
| Monster light | sky light vs `nextInt(32)`, block light limit, light <= `uniform(0,7)`, thunder darken 10, per dimension | same |
| Position checks | 24-block distance, 24 from world spawn, `isValidEmptySpawnBlock`, ON_GROUND / IN_WATER / IN_LAVA / NO_RESTRICTIONS, per-kind `checkSpawnRules`, spawn box free, no liquid for land mobs | same, 60 kinds' predicates ported (tags `*_spawnable_on`, sea level windows, slime chunks, surface slimes by moon phase, bat, drowned, guardian, strider, turtle, polar bear ...) |
| Despawn | category despawn distance (water ambient 64, else 128), 3-D distance, `removeWhenFarAway` false for animals | same |
| Chunk generation | `spawnMobsForChunkGeneration` with `creature_world_gen_spawn_probability` | `chunk_generation_spawns`, once per freshly generated chunk |

Added after the first report: `Mob.persistenceRequired` (`MobState::persistent`, saved as
`PersistenceRequired`) is set by item pickup, taming and breeding; persistent, named and leashed
mobs are skipped by `check_despawn` and by the cap counts. `AgeableMob.finalizeSpawn` baby chance
(5% for every animal after the first of its group) applies to natural and chunk-generation spawns.

Fixed afterwards: entities that block building (boats, minecarts, shulkers) now reject a natural
spawn inside them; the global cap sums every region of the same world through a per-world census
(each region publishes its counted mobs and spawnable chunks, neighbours read the last two
ticks); squid, glow squid and dolphins use the 5% baby chance; cod, salmon and tropical fish
spawn as a school (first fish leads, the rest follow and swim back once more than 11 blocks away,
a missing leader frees them; a lone leader disbands 1 in 200 ticks, loose fish adopt or become leaders within 8 blocks up to the cluster size).

Still differs (honest list):
- Nether fortress and bastion placement and the fortress piece tree are the vanilla ones:
  `rust_fortress.rs` re-implements `random_spread` (LCG), the weighted fortress/bastion pick with
  biome retry, and `NetherFortressPieces` with its exact random sequence. It was checked
  against the 26.3 server itself (a harness running its own generation): 453 piece boxes and 147
  placement chunks matched, and the regression tests carry those values. The world still places
  only the blaze balcony template instead of the full fortress blocks, and trial chambers still
  use their whole bounds (the jigsaw assembler is Ferrite's own).
- The census is not a single lock-step count: regions tick in parallel, so a neighbour's spawns
  of the same tick are visible only once it has published them (right after its spawn pass).

### Pathfinding (`PathType` malus, 26.3)
Done: blocked fence/wall/closed gate, lava, powder snow, damaging blocks and leaves as a *feet*
block (leaves as ground were already walkable in vanilla, so that earlier "diff" was wrong);
fire 16, water 8, water border 8, honey 8, fire and damaging neighbours 8; euclidean step cost
plus malus; vanilla `followRange * 16` node budget.
`UNPASSABLE_RAIL` (mobs that do not start on a rail never enter one) and
`BIG_MOBS_CLOSE_TO_DANGER` (mobs one block wide or more check the +x/+z neighbour columns, danger
there costs at most 4) are modelled with a one-column-wider box approximation.

### Movement and look controls
Done: `MoveControl` body turn limited to 90 degrees per tick, `LookControl` head 10 degrees per
tick and pitch 40, head clamped to 75 degrees from the body when moving, vanilla ground
acceleration `0.216 / friction^3` and the 10-tick jump delay.
