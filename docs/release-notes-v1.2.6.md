# Ferrite 1.2.6

> Gameplay gaps and bug fixes, saved command state, and faster world generation.

## Added

- Paintings can be hung, lead knots can be tied to fences, and frames and armor stands can be placed.
- Name tags name mobs. Water buckets scoop up and pour out fish, axolotls and the other bucket mobs.
- Brown and blue eggs hatch their chicken variants. The recovery compass points at the last death.
- Consumable effects, including suspicious stew and the ominous bottle.
- The console and RCON get the answer of `/give`, `/xp`, `/clear` and `/enchant`.

## Fixed

- Scoreboards, teams, boss bars, command storage, scheduled functions, player tags, the world
  border, `/attribute` changes, `/random` sequences and stopwatches survive a restart.
- A thrown item's metadata no longer disconnects the client.
- Command blocks that change blocks now wake redstone and fluids.
- `/tag` reaches entities that are not players, and player commands honour every selector option.
- End gateways, the dragon's boss bar, the Nether death respawn, effects after a relog and
  underwater breathing with conduit power.
- Foxes stay on high platforms when they flee.

## Performance

Measured on the development PC (i5-14600KF), release builds without LTO, chunks per second of
overworld generation, before and after each change:

- Ore placement: about 8.6% faster on one thread.
- Workers no longer queue for a neighbour's terrain while other terrain they need is missing:
  about 2% faster on 8 threads and 4% on 16, plus about 1.5% and 3% from building the ring
  outside the neighbourhood while waiting. That last step can build terrain nobody asks for at
  the edge of the requested area.

These are separate measurements and do not add up. The numbers in the README charts are still
those of 1.2.4.

## For contributors

- `cargo build --profile release-dev` rebuilds in seconds instead of minutes (no LTO, incremental).
