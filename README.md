# Dreamore

**Dream + Ore.** A first-person pixel dreamcore game about mining minerals, building a base, survival and science. Made with Rust and Bevy.

You wake up on an island with a camp and a mine. Mine minerals, build a base, craft tools and dig deeper and deeper. Then unlock the **Irradiator** and synthesize new elements in it until you fill the **Larbador table**. The world is 3.3 × 3.3 km: an archipelago, the Amber Forest, the Dunes, the seabed and caves. It is home to fish, snails, hamsters and bees. There is a PDA with notes, a record player, a vending machine, and multiplayer over LAN or through playit.gg.

This is a **pre-release (DEMO)**. The game is in Russian and English (Settings).

## How to play

1. Open [Releases](https://github.com/Potato-Corp/Dreamore/releases) on the right side of the page and download `Dreamore-Windows.zip`.
2. Unzip it into any folder.
3. Run `dreamore.exe`. The `assets` folder must stay next to it.

Requires Windows 10 or 11 and a graphics card with DirectX 12 or Vulkan support. Saves are stored in `%APPDATA%\Dreamore`.

## Controls

| Key | Action |
| --- | --- |
| W A S D | walk |
| Shift | run |
| Space | jump; in water — swim up |
| Ctrl | crouch; in water — swim down |
| LMB / RMB | hit, dig / use, place |
| E | pick up, open, use; inventory |
| Q / Ctrl+Q | drop one item / the whole stack |
| 1–9 | hotbar slots |
| H | inspect the held item |
| Z | zoom |
| V | rotate a block while building |
| G | building: 1×1 grid or free placement |
| R | rotate a bridge |
| Y | shovel: mode |
| L | list of effects |
| M / B | map / map marker |
| T, / or Enter | chat (`/help` — commands) |
| Esc | pause |
| F11 | fullscreen |

Keys can be rebound in Settings → Controls.

## Building from source

You need [Rust](https://rustup.rs) (stable).

```
cargo build --release --no-default-features
```

The game will be built to `target\release\dreamore.exe`. Run it from the project folder, otherwise it won't find `assets`. You can also set the path yourself: `BEVY_ASSET_ROOT=<project folder>`.

Without `--no-default-features` you get the development build. It has debug commands (`/help debug`), a test world and a patch world.

## What's where

- `src`: the game code. Each module is a separate Bevy plugin.
- `assets`: music, sounds, textures, shaders (`.wesl`), content settings in RON (minerals, the Larbador table, Irradiator reactions, PDA).
- `tools`, `scripts`: icon and sound generators, screenshots for checks.
- `docs`: the game design (`DESIGN.md`), art style (`ART.md`), plans and the pre-release report (`PRERELEASE_REPORT.md`). These are in Russian.
- `wiki`: a mineral reference page.
