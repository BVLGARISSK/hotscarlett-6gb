# Credits

The git history is kept intact. Commits taken from elsewhere name the source commit and keep their author.

## Lineage

```
Marvisak/VIctory
 └─ fxceless/victory-fork
     └─ avatarmanz/VIctory-7900XTX (0a43566)
         └─ codec-d/cool_fox (f4b48ad)
             └─ Scarlett branch, scarlett-fox (bc264a4)
                 ├─ OP-lite (Op-lite, 2026-11-28)
                 │   └─ this branch, oplite-wip
                 └─ wip-perf
```

- **[VIctory](https://github.com/Marvisak/VIctory)** by **Marvisak** and its contributors: the loader, the
  runtime services, the Direct3D 12 back end and the shader recompiler. Almost everything here is theirs.
- **[fxceless/victory-fork](https://github.com/fxceless/victory-fork)**: the fork the line started from, and
  the people whose pull requests it carries. Also the reference water fix (`cd93552`).
- **[avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX)**: the base of cool_fox.
- **[codec-d/cool_fox](https://github.com/codec-d/cool_fox)**: the base of the Scarlett branch.
- **The Scarlett branch (`scarlett-fox`) authors**: Series X mode, the memory hooks, shaders translated ahead,
  the launcher. Its full write-up is in [docs/README-scarlett-fox.md](docs/README-scarlett-fox.md).

- **[Op-lite](https://github.com/Op-lite)**: the Scarlett branch and its continuation OP-lite, this
  branch's base (speed, memory and picture fixes, DLSS through Streamline, audio, keyboard and mouse;
  see [docs/README-oplite.md](docs/README-oplite.md) for its own credits).

## Taken into this branch

- **Yaekai**: port constants (`crates/victory-gpu/src/port.rs`, `inplace.rs`), cherry-picked from `59a643b`
  with its author kept.
- **clankenjoyer / scarlet-fps**: the copy-back limit (`24e9826`) and the two water light program hashes.
- **trustno1 / VIctory-NVIDIA**: the reference for running with DLSS on NVIDIA and for the water fix
  (`64d4931`). No code taken yet.

## Credited upstream (kept from the Scarlett branch)

- **[DexNom/VIctory](https://github.com/DexNom/VIctory)**: ray tracing fixes, cube gradients, sparse textures.
- **[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD)**: the ambient light idea,
  pipeline workers, and work by romainhedouin.
- **[FQY55kai/ZJOU-VICTORY](https://github.com/FQY55kai/ZJOU-VICTORY)**.
- **[myokex/victory-amd](https://github.com/myokex/victory-amd)**: the guard over every view of a page (with
  Spexivus, joroyt and tightfall), and Joshua Odom's reads into title memory.
- **Geckomacabre** and **cxy0072019-sketch**: the texture read-back.
- **[XCL](https://github.com/ivall/xcl)** (GPL-2.0-only) was read for how the same title behaves under another
  layer. None of its code is here.

## This branch

The upload pool, failure cache, heap fallback, range diagnostics, CUDA probe, launcher switches and the
measurements were made with [Claude Code](https://claude.com/claude-code) and tested on an RTX 5070 Ti PC.

If you're one of the authors above and something is credited wrong or missing, open an issue and it will be
fixed.
