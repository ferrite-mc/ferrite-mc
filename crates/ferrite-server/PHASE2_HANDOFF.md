# Phase 2 gameplay continuation

> **Historical (2026-11-28).** This note predates the current item component codecs, tool-aware
> mining, chunk lighting and multi-block placement work. Use `docs/BACKLOG.md` and the source;
> the limitations below are not the current state.

The working tree remains uncommitted. Creative and survival block interaction now use the shared retained chunk source, asynchronous nearby-column loading and a collision-shape raycast; updates are sent to chunk trackers, and mutation is synchronized with chunk streaming. Placement handles axis, horizontal facing, slab/stair half, replaceability, waterlogging, player collision, and survival stack decrement; console commands now route through the command dispatcher and `/stop` reaches the normal shutdown path.

Integration coverage includes the original creative-break broadcast regression, streaming a changed chunk to a later joiner, reach rejection, creative placement and collision, survival timing, Commands packet filtering, console stop, and saving a bot's broken block on shutdown. The three requested package tests, including the process-level console test, passed in the original workspace after the latest changes, as did scoped clippy and formatting. Workspace-wide formatting remains affected by concurrent out-of-scope changes.

Remaining limitations requiring follow-up: the item crate currently models NBT component patches but does not provide the 26.3 component network codecs, so play `ItemStack` still rejects nonempty component patches; tool-aware survival mining is not implemented; block changes retain existing lighting rather than recomputing it. Placement currently sets a single block state and does not implement multi-block or neighbor-dependent behavior such as door halves or slab merging. Full-workspace fmt/clippy may be blocked by concurrent work in crates outside this task's ownership.
