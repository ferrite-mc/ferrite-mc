# Documentation map

Current as of **2026-12-02 (`v1.0.0`)**.

## Current references

- [`release-notes-v1.0.md`](release-notes-v1.0.md) — official 1.0.0 release notes and packages.
- [`../README.md`](../README.md) (English, default) / [`../README.ko.md`](../README.ko.md) (한국어) — v1.0.0 benchmarks, strengths vs Pumpkin & Paper/Folia, worldgen oracle parity, architecture, quick start, and crate map.
- [`handoff/2026-12-01-worldgen-complete.md`](handoff/2026-12-01-worldgen-complete.md) — v1.0.0 worldgen parity report (Overworld/Nether/End oracle numbers, 20 non-Jigsaw structures, 2.37× optimization).
- [`handoff/2026-11-29-current-state.md`](handoff/2026-11-29-current-state.md) — 800-bot benchmark, mimalloc & PGO measurements.
- [`BACKLOG.md`](BACKLOG.md) — single open work queue.
- [`COMMANDS-STATUS.md`](COMMANDS-STATUS.md) — command-tree parity and remaining command blockers.
- Gameplay and world:
  - [`end-dimension.md`](end-dimension.md) — End fight, gateways, credits and remaining gaps.
  - [`world-interaction-audit.md`](world-interaction-audit.md) — fluids, gravity, neighbors and crops.
  - [`pistons.md`](pistons.md) — piston behavior and client-only checks.
  - [`worldgen-host.md`](worldgen-host.md) — Java worldgen host and the deferred Rust worldgen plan.
- Operations:
  - [`CONFIG.md`](CONFIG.md), [`CONFIG-PAPER.md`](CONFIG-PAPER.md), [`windows-console.md`](windows-console.md)
  - [`manual-checklist.md`](manual-checklist.md) — checks that require a real Minecraft 26.3 client.
  - [`NET-WRITER-OFFLOAD.md`](NET-WRITER-OFFLOAD.md), [`OPTIMIZATIONS.md`](OPTIMIZATIONS.md),
    [`perf/README.md`](perf/README.md)

## Historical notes

These are kept for provenance. They describe earlier branches or one-off sessions and are **not**
the current work queue. Check the source and `BACKLOG.md` before acting on them.

- [`claude-lanes-2026-11-14.md`](claude-lanes-2026-11-14.md) — historical two-lane ownership
  split; its plugin API lane was removed on 2026-11-18.
- [`coordinator/remaining-2026-11-11.md`](coordinator/remaining-2026-11-11.md)
- [`coordinator/cleanup-2026-11-11.md`](coordinator/cleanup-2026-11-11.md)
- [`coordinator/orca-4lane.md`](coordinator/orca-4lane.md)
- [`handoff-runtime-worlds-2026-11-11.md`](handoff-runtime-worlds-2026-11-11.md)
- [`handoff/`](handoff/) — older per-lane briefs, status notes and handoffs (the 2026-11-29
  current-state handover above is the exception).
- [`release-notes-v0.1.6.md`](release-notes-v0.1.6.md),
  [`release-notes-v0.2.1.md`](release-notes-v0.2.1.md) — historical release notes.

## Conventions

- Do not add a new "remaining work" list outside `BACKLOG.md`; link to it instead.
- Mark a handoff or coordinator note historical when a later lane supersedes it.
- Keep real-client-only checks in `manual-checklist.md` and label automated test results separately.
