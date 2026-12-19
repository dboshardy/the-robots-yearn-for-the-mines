# The Robots Yearn for the Mines

Working title. A defensive RTS about mining colonies in space.

Design document: https://claude.ai/artifact/7Qa7huRLKH48GKvPYiF7ih

## Layout

| Path | What |
| --- | --- |
| `crates/core` | Game core (Rust, no Godot types): units, spatial grid, fixed 20 Hz tick on its own thread with a worker pool, render buffers |
| `crates/godot-bridge` | GDExtension: the `Battle` class Godot scripts call |
| `game/` | Godot 4.7 project: models, shaders, camera, HUD, debug tools |
| `tools/` | Setup script for Windows |

The game core runs on a thread of its own. Each tick it updates every unit in
parallel, then writes one render buffer per unit kind in Godot's MultiMesh
layout. The main thread copies those buffers into the GPU; the shader
interpolates between ticks. Results are identical at any thread count (a test
checks this).

## Setup

You need Rust (stable) and Godot 4.7.

```
make setup     # Windows: winget; macOS: Homebrew; Linux: rustup components
make doctor    # check the tools
make run       # build the extension (optimized), import, run
```

On Windows, run `make` from Git Bash (`make setup` installs it). If a tool
was installed after the terminal opened, open a new terminal. The Makefile
also looks for cargo in `%USERPROFILE%\.cargo\bin`.

Godot is found by `tools/find-godot.sh`: PATH (`godot`, `godot4`), then
winget, Scoop, Chocolatey, Program Files and Steam installs, the folder that
contains this repository, Downloads and Desktop, and `/Applications` on
macOS. `make doctor` prints the path it uses. If it is not found, set it
once in a file named `local.mk` in the repository folder (not committed):

```
GODOT=/e/GameDev/Godot_v4.7-stable_win64.exe
```

or per command: `make run GODOT="/c/path/to/Godot_v4.7-stable_win64.exe"`.
In Git Bash, `E:\GameDev\Godot.exe` is written `/e/GameDev/Godot.exe`.

Other targets: `make help`. The ones you will use most:

| Target | What |
| --- | --- |
| `make run ARGS="--wave=5000"` | run with launch arguments |
| `make edit` | open the Godot editor |
| `make showcase` | model showcase: Gatling gun firing in every damage state |
| `make test` / `make lint` / `make fmt` | automated tests, clippy, rustfmt |
| `make bench` | tick time at 5,000 and 20,000 drones, 1 thread vs all |
| `make smoke` | headless run with 4,000 drones, prints stats |
| `make shot` | screenshot to `shots/shot.png` |

## Controls

| Input | Action |
| --- | --- |
| Arrow keys, screen edges, middle drag | pan |
| Mouse wheel | zoom |
| Ctrl + middle drag | rotate and tilt |
| `[` / `]` | rotate |
| Home | reset camera |
| Left drag | box select Colony units |
| Left click / double click | select one unit / every unit of that kind on screen |
| Shift + select | add to the selection |
| Right click | move the selection there (spread out around the point) |
| Shift + right click | add a waypoint after the current move |
| H | hold ground where the units stand |
| Esc | clear the selection |
| 1-4 or click a marker (before landing) | land at that site |
| 1 / 2 / 3 / 4 | build mode: wall, machine gun, autocannon, mortar |
| 5 / 6 | conveyor, hub |
| 7 / 8 / 9 / 0 / B | small drill, large drill, crystal drill, munitions plant, robotics factory |
| X | demolish mode (half the ore spent comes back) |
| Left drag (wall, conveyor) | draw it; snaps to 15 degrees; wall ends snap to wall ends and guns, conveyor ends to buildings and conveyor ends |
| G / Ctrl (wall, conveyor) | snapping on or off / free angle while held |
| Left click (guns, buildings) | place it; a gun on a wall stands on top |
| Tab (guns, buildings) | Auto (also lays the conveyor to the nearest node) or Manual (node only) |
| R (guns) | turn the next gun 45 degrees |
| Esc / right click | leave build mode |
| Left click a structure | show it in the panel |
| Q / C (factory shown) | queue a builder bot / cancel the last |
| F8 | debug mode: endless resources, instant construction |
| R (after defeat) | restart |
| `` ` `` | debug console |
| F3 | performance overlay |
| F9 | wave of 2,000 drones |

### Debug console

```
spawn <kind> <count> [x z] [spread]   kinds: drone, walker, crew, builder_bot
land <n>                              land at site n
debug on|off                          debug mode (F8)
fortress                              milestone 2 test base: wall ring, guns never run dry
wave <count>                          a wave of drones now, split over the spawn nodes
stress <count>                        remove all Hive, then wave <count>
spawning on|off                       scheduled spawning (trickle and waves)
kill hive|colony                      remove every unit of a side
speed 1|2|3                           game speed
threads <n>                           restart with n worker threads (0 = cores - 1)
```

### Launch arguments

Pass after `--` (or through `ARGS=` in make):
`--seed=N` (default: random each launch; shown in the F3 overlay),
`--threads=N`, `--wave=N`, `--nospawn` (scheduled spawning off),
`--site=N` (land at site N at once), `--debug` (debug mode),
`--fortress` (milestone 2 test base), `--pick` (with `--shot`/`--smoke`: stay
on the site picker; they land at site 1 otherwise),
`--cam=x,z,distance,yaw_deg`,
`--shot=PATH --ticks=N` (screenshot and quit), `--smoke --ticks=N` (print
stats and quit).
