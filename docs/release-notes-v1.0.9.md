# Ferrite 1.0.9

> Join stability, chunk-stream efficiency, vegetation support, and a faster benchmark workflow.

## Fixes

- **Joining no longer ends in a false `Timed out`.** A keepalive's unanswered timer now starts
  when the packet is actually flushed, not when it is queued behind a chunk burst. The default
  per-connection outbound budget was raised to 16 MiB so a view-distance-16 join can drain
  without tripping the slow-client policy.
- **Breaking the ground now removes the plant above it.** Short grass, fern, dead bush, bush,
  firefly bush, sweet berry bush, tall grass, large fern, pitcher plant, and dry grass follow
  vanilla's `canSurvive` support rules, so no floating plants remain after the grass block below
  is broken.
- **Freshly generated chunks now report daylight.** Chunks with no stored sky-light sections
  (the flat test world and chunks generated before lighting) used to answer `light_level` with 0,
  so saplings and pitcher crops saw permanent darkness and never grew. They now use the open-sky
  fallback; the Nether and the End keep their sky-light-free behavior.
- **Chunk streaming spends less CPU per tick.** `chunks_tick` only inspects a bounded window of
  the spiral queue (four batches) instead of looking up all 1,200 prefetched chunks for every
  viewer every tick. Join storms and high-view streaming keep the same send order with far fewer
  cache lookups.
- **Benchmarks no longer have a hidden 27-second tail.** The keepalive RTT sample now follows the
  configured walk time, so a quick run finishes when it says it will. A missing fixture world
  now exits with a clear message instead of panicking.

## Bench UI

- Added a **50-bot Superflat quick check** preset and an ETA chip that updates with the chosen
  walk time.
- Run history is persisted locally, can be exported as JSON, and `Ctrl+Enter` starts a run
  (`Esc` stops one).
- Fixture presets are disabled with an explanation when no fixture world is available.

## Release hygiene

- The release workflow now refuses a tag that does not match the workspace version, serializes
  runs per tag, and uses `docs/release-notes-<tag>.md` for the release body when present.

**Full Changelog**: https://github.com/ferrite-mc/ferrite-mc/compare/v1.0.8...v1.0.9
