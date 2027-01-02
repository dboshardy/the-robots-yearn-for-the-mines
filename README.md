# The Robots Yearn for the Mines

Working title. A defensive RTS about mining colonies in space.

Design document: https://claude.ai/artifact/7Qa7huRLKH48GKvPYiF7ih

## Layout

| Path | What |
| --- | --- |
| `crates/core` | Game core (Rust, no Godot types): units, spatial grid, fixed 20 Hz tick on its own thread with a worker pool, render buffers |
| `crates/godot-bridge` | GDExtension: the `Battle` class Godot scripts call |
| `game/` | Godot 4.7 project: models, shaders, camera, HUD, debug tools |
| `game/data/missions/` | Mission map files; `first_mission.toml` is the first mission |
| `game/data/tuning.toml` | Tuning file: unit, weapon and structure stats and costs, line costs, map sizes |
| `tools/` | Setup script for Windows |

The game core runs on a thread of its own. Each tick it updates every unit in
parallel, then writes one render buffer per unit kind in Godot's MultiMesh
layout. The main thread copies those buffers into the GPU; the shader
interpolates between ticks. Results are identical at any thread count (a test
checks this).

Blasts go through one effects pipeline (`game/scripts/effects.gd`): pooled
GPU particle presets for flash, fireball, smoke, dust, debris, sparks and the
ground shockwave, plus a few pooled flash lights. `Explosion.spawn(...)` calls
it. Smoke and fire everywhere are soft camera-facing sprites. Models are built
from kit parts (`game/scripts/model_kit.gd`); kit boxes have chamfered edges.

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

## Tuning file

`game/data/tuning.toml` holds the numbers a designer changes without a
rebuild (`crates/core/src/tuning.rs`):

- `[rules]`: ore in each landing site's vein as a share of the quota
  (`site_vein`), ore in all deposits together in quotas per miner on the map
  (`ore_per_miner`), the most minutes one large drill may need for a deposit
  (`deposit_minutes`), and the minutes it takes to empty a landing site's
  vein (`large_drill_minutes`).
- `[map.small]`, `[map.medium]`, `[map.large]`: width, landing sites, quota
  and the fewest and most other miners of each map size.
- `[miners]`: lowest and highest base level of other miners at each
  difficulty (`normal_min`, `normal_max` and so on), and the share of a light,
  heavy and energy round's damage that structures take when miners fight;
  minutes between two new deposits (`expand_minutes`) and two levels
  (`level_up_minutes`) of another miner's base; minutes until its first raid
  (`raid_first_minutes`) and between raids (`raid_every_minutes`, 0 for none);
  units in a raid at level 0 (`raid_units`) and more per level
  (`raid_units_per_level`).
- `[lines]`: ore per meter of walls, conveyors and trenches; ore per mine;
  meters of conveyor built per second without a worker
  (`conveyor_build_speed`) and how many times faster conveyors and hubs build
  with one near (`worker_build_factor`);
  items per second small, medium and large turrets pass on.
- `[power]`: MW per meter of conveyor and electrified wall, MW per energy
  mine; conveyor speed and item gap factors with full power.
- `[unit.<kind>]`: speed, radius (at most 2.2), turn rate, hit points; for
  built units also ore, crystals, build time and magazine.
- `[weapon.<kind>]`: range, minimum range, rate, damage, splash, projectile
  speed or flight time, turn rate, sweep.
- `[research.<topic>_N]`: ore, crystals and seconds of each research
  level N (1 to 3).
- `[structure.<kind>]`: hit points; ore, crystals and MW (`mw`) for those not
  built by length; MW supplied (`mw_out`) for generators.

The game reads the file at start and checks it once a second; a change
applies without a restart and a panel at the top says "Tuning reloaded".
A file with any error (unknown section or key, a value that is not a number
or is below 0, a radius above 2.2) changes nothing: the panel lists the
errors with their line numbers until the file is fixed. Every key is
optional; a missing key keeps the value in code. Hit points already on the
field keep their value against a new maximum. `--tuning=<path>` reads
another file. To write the file again from the values in code:
`cargo test -p game-core write_tuning_file -- --ignored`.

## Title menu and tutorial

A launch with no arguments opens the title menu over the map: First landing
(the mission file below), Tutorial, Random map (a new seed; asks for the map size), Quit. Esc or F10
during a battle pauses it and opens the pause menu: Resume, Leave (once the
battle is won), Restart, Main menu, Quit. Any launch argument skips the title menu.

The Tutorial plays `game/data/missions/tutorial.toml`: the first mission's
map, landing at the canyon site, 2,500 ore, two nests, 8 minutes to the first
wave and small waves. The wave editor's saved curve, difficulty and
escalation do not apply (escalation x1.25 every 10 minutes). A 12-step guide
covers the camera, drill, hub, gun, wall, unit orders, threats, power, trenches and
mine fields, seismic sensors, how to win and the battle report; steps
that ask for a structure end when it is built.

`make mission-sim` plays the first mission headless at full speed
(`crates/core/tests/mission_sim.rs`, about 30 s) and prints the course of
each battle: with only the landing base the Core falls at about 17.1
minutes; with eight more machine guns on the front line, at about 17.3. It also
checks when combat robotics can come in: level 1 at 10.2 to 11.2 minutes with
eight guns and one crystal drill, at 6.5 to 7.5 when no guns are built.

## Mission map file

`game/data/missions/first_mission.toml` is the first mission
(`crates/core/src/mission.rs`). The game starts from it, and again on each
restart; it is not reloaded while playing.

- `[mission]`: `name` (shown on the site picker), `seed` (terrain, deposits,
  the landing sites and the enemy area all come from it), `size` (`small`,
  `medium` or `large`; missing: small), `aliens` (`hive` or `ascendant`;
  missing: from the seed, even odds), `site` (0: the
  player picks; 1 and up: land there at once), `biome` (`cratered`,
  `temperate_forest`, `rainforest`, `desert`, `tundra` or `glacier`;
  missing: from the seed), `craters` (`none`, `light`, `medium` or `heavy`;
  missing: the biome's default), `water` (percent of the ground under
  water, 0 to 40; missing: the biome's default), `quota` (ore the landlord
  takes; missing: the map size's in the tuning file), `miners` (other
  miners on the map, 0 to 2; missing: from the seed within the map size's
  range), `miner_level` (how far their bases are built, 0 to 5; missing:
  from the difficulty). The tutorial and the first mission are `cratered`
  with a quota of 10,000; the first mission has one other miner, the
  tutorial none.
- `[start]`: ore in the Core's store, crew and walkers that land.
- `[hive]`: seconds to the first wave and between waves, jitter; wave sizes
  and when breachers, warriors and tunnelers join (these two apply only
  while no wave curve is active in the F6 editor). Any Hive or Ascendant
  kind can join with `<kind>_from_wave` and `<kind>_per_drones` (one per
  that many drones in a wave); the first mission adds striders from wave 8
  and colossi from wave 12.
- `adapt` in `[hive]`: 1 (default) lets waves change direction and surge when
  they are beaten back, 0 keeps them on the shortest path (the tutorial).
- `[ascendant]`: the same keys, used when the enemy is the Ascendant.
  Waves count striders, and `<kind>_per_striders` replaces `_per_drones`.
- `[nest.N]`: x and z of each Hive nest or Ascendant gate (meters from the map center, x east,
  z south). Without any, 2 to 4 nests, or 2 gates, are placed
  from the seed.

Difficulty, escalation and the wave curve come from the wave editor (F6) as
before. `--seed=N` skips the mission file and generates a map from that seed.
`--mission=PATH` reads another file. A file with errors is not used: the
battle starts from a random seed and a panel at the top lists the errors.

## Map sizes and enemies

| Size | Width | Landing sites | Other miners | Quota | Landing site vein |
|---|---|---|---|---|---|
| Small | 512 m | 4 | 0 to 1 | 10,000 | 6,000 |
| Medium | 768 m | 5 | 0 to 2 | 15,000 | 9,000 |
| Large | 1,024 m | 6 | 1 to 2 | 20,000 | 12,000 |

- All ore deposits of a map together hold miners × quota × 3, where miners
  counts the player. The vein of a site where a miner lands is 60% of the
  quota, also when a mission file sets the quota. The rest is split evenly
  over all other ore deposits, the veins of unused sites included.
- No deposit takes one large drill at full power more than 30 minutes
  (`deposit_minutes`). Deposits are added where the split would exceed that.
- Crystals and ridges keep the same density on every size.
- A large drill empties a landing site's vein in 20 minutes at richness 1 and
  full power, whatever the map size (richness: open plain 1.5, ridge 0.9,
  others 1). One conveyor carries 4 ore a second, 7.5 with full power, so
  faster drills need a second one.
- `make budget` prints what one landing site vein pays for in defenses,
  production, units, ammunition and research, from the tuning file
  (`ARGS=medium` or `ARGS=large` for the other sizes).
- Each map has one enemy, the Hive or the Ascendant.
  - The Ascendant come from 2 gates (4,000 HP, 2,000 shield, 9 armor)
    instead of nests. Without a wave curve: first wave at 7 minutes, then
    every 2 minutes, counted in striders per gate (1, 1, 1, 1, 2, 2, 3, 4,
    6), from the 7th wave one colossus per 6 striders (at least one). No
    trickle. Escalation, the sentry and difficulty apply.
  - With a wave curve active, a strider costs 25 supply and a colossus 80.
    Supply too small for a unit is saved for that gate's next wave. The
    editor's chances are for the Hive only.

## Other miners

`crates/core/src/miners.rs`. Other miners land on free landing sites and have
their own Core, ore, power and conveyors. They build, mine and attack
(`crates/core/src/foreman.rs`) at the player's prices.
The player's color scheme is unchanged; everything of another miner is orange.

- Level 0 is a Core, a small drill and 2 machine guns. Level 1 adds a large
  drill, a munitions plant, 6 machine guns and short walls; 2 a closed wall,
  autocannons, mortars and scouts; 3 a medium factory, Gatling guns, flamethrowers, mine fields
  and walkers; 4 lancers, arc projectors, heavy cannons and electrified
  walls; 5 a large factory, a second wall, level 3 guns and heavy walkers.
  Every base has a small factory, and every wall a gate on the side away from
  the nests. The level at landing comes from the difficulty (`[miners]` in
  the tuning file).
- Rebuilding: what was destroyed is placed again after 20 s, once no armed
  enemy is within 45 m, if the base has ore. Bots replace dead workers. A base
  without workers and without a small factory builds nothing.
- Deposits: every `expand_minutes` a base runs conveyors and hubs to the
  nearest deposit that nobody mines, and builds a drill and up to 3 guns
  there (at most 2 + level at a time). It takes one crystal deposit, and none
  within 70 m of another Core or 50 m of armed enemies.
- Level: `level_up_minutes` after the last level it starts on the guns, walls
  and factories of the next, up to 5.
- Raids: the first after `raid_first_minutes`, then `raid_every_minutes` after
  the last one ended (each 20% more or less). `raid_units` +
  `raid_units_per_level` × level units at most, 2 stay home; with less than
  half of that it waits. 7 of 10 raids go for the nearest base, the others for
  the one after. The units gather 65 m out, fight units within 26 m, then
  shoot what the fewest guns cover, structure by structure. They go home below
  40% of their number, 20% of their rounds, or when their own Core is below
  half its HP. Level 1 and 2 bases send anti-swarm units, 3 and up walkers.
- Their structures show once seen and stay shown.
- Guns and units shoot another miner's units like aliens, and its structures
  when no unit is in range. Right click a structure with units selected to
  attack it, or use Focus (T) with a gun. Conveyors, trenches and mine fields
  are not targets.
- Destroying its Core hands over its remaining structures, units and deposits.
  Its stored ore is lost. Captured structures need a conveyor to the player's
  Core for shells and ore.
- Aliens attack every base (`crates/core/src/prey.rs`). Each nest or gate
  sends its waves at the Core nearest to it by walking distance; walls and
  other structures do not count. If none is nearest to the player, the one
  with the smallest detour still attacks the player. When that Core falls,
  its units go on to the nearest Core left. A Core that aliens destroy also
  hands its remains to the player.
- On the minimap, a nest whose waves go for another miner is orange once
  seen, and has no threat arc before. The wave warning counts only waves at the player, and only those
  are scored for the difficulty.

## Rules

- Win by doing both, in either order (`crates/core/src/victory.rs`). They must
  be true at the same moment, so ore spent again has to be mined again.
  - Quota: hold the map's ore quota in the Core's store at once (`quota` in
    the mission file, or the map size's). Ore spent on building does not count.
  - Nests: destroy every Hive nest or Ascendant gate. A nest (6,000 HP) stands on each
    spawn node from landing; guns and units fire on it like any Hive unit.
    A destroyed nest's node stops spawning. The console's Hive kill spares
    nests.
  - Holding out against waves does not win.
  - A won battle pauses and offers two choices. Leave: the landlord takes
    the quota, the ore above it is kept, and the battle ends. Keep mining:
    the battle goes on with no more waves, and Leave is in the pause menu.
    Ore can still be spent; if the store holds less than the quota on
    leaving, the landlord takes what there is. What is kept has no use until there is a campaign.
  - The top-left panel shows the ore held, the ore still short of
    the quota and the nests standing.
- Lose: the Core is destroyed, also after winning, until the player leaves.
- Battle report (F7; opens on its own when the player leaves or the Core falls;
  `crates/core/src/report.rs`, `game/scripts/battle_report.gd`):
  - Outcome, time since landing, wave reached.
  - Curves sampled every 10 s (after 720 samples, every other one is
    dropped and the interval doubles): ore and crystals in the Core's store;
    rounds made and fired per minute; Colony and Hive unit counts. Hover a
    curve for its values. No samples are taken while debug mode is on.
  - Hive units killed per weapon, and per kind.
  - Structures and conveyors destroyed per sector: eight 45° sectors
    around the Core (E, SE, S, SW, W, NW, N, NE). Demolished ones do not
    count.
  - Colony units lost per kind.
  - Esc or F7 closes it; R starts a new battle once it has ended.
- Threat awareness:
  - Minimap, bottom left: terrain, fog, structures, Colony units (green),
    Hive groups in sight (red), alert pings, and the camera's view. Left
    click or drag moves the camera; right click moves the selected units
    (Shift queues).
  - Threat arcs on the minimap point from the Core toward spawn nodes not
    yet scouted (about 30 degrees each side); a scouted node shows as a
    diamond. Arcs brighten when the node's wave is due within 30 s.
  - Wave warning, top center, 30 s before a wave: size and direction.
  - Arrows at the screen edge point to Hive groups in sight that are off
    screen (with their count) and to spawn nodes whose wave is due or
    launched in the last 20 s.
  - Alert log above the minimap: wave launched, structure under attack
    (once per structure per 10 s), structure or drill lost, conveyor
    wrecked, Colony unit killed. Repeats within 5 s add a count.
- Hive roster. Waves add specialists on top of their drones: from the 4th
  wave one Breacher per 8 drones, from the 5th one Warrior per 25, from
  the 6th one Tunneler per 30 (at least one each).
  - Breacher: runs at the nearest wall section, ignoring gaps, and explodes
    on contact (1,000 damage to structures within 4 m, before armor; 120 to
    Colony units).
  - Warrior: 500 HP, claws for 3x drone damage and spits at Colony units
    or structures within 18 m. Drones within 16 m keep its pace and claw
    for 1.5x damage. When it dies, those drones scatter for 6 s.
  - Tunneler: walks toward the base and burrows within 110 m of the Core or
    18 m of any structure. It digs at 3 m/s in a straight line to the
    built structure inside the base with the fewest guns within 32 m
    (not a wall, gun, conveyor or the Core), and surfaces beside it with
    12 drones.
- Seismic sensor (B, E; 100 ore): a dig within 40 m is detected. Its exit
  shows as a red circle with a countdown, a dashed line from the dig front,
  a minimap mark and an alert. One sensor gives an 8 m circle; each more
  sensor in range halves it. Without a sensor a tunnel shows only in its
  last 2 s, as a dark patch. Mortar or lance rounds landing within 6 m of
  the exit collapse the tunnel after 150 damage (6 mortar shells), killing
  everything in it. Use a mortar's Fire at spot or Barrage on the circle.
- Trench (B, T; 2 ore per m, up to 48 m, 2 m wide): units walk over it.
  Drones and breachers cross at 0.2x speed, warriors and tunnelers at
  0.7x. Colony units standing in it take half damage from claws, spit and
  breacher blasts. The Hive does not attack trenches or mine fields, and
  nothing else (walls, conveyors, buildings) can be built on them.
- Mine field (B, N; 10 ore per mine): a rectangle 4 to 32 m a side, mines
  2.5 to 8 m apart (default 4 m). A mine goes off when a Hive unit comes
  within 2 m: 150 damage within 4 m, Hive units only. Builders rearm spent
  mines for 5 ore each once no Hive unit is within 15 m.
- The Ascendant: striders (hp 900, armor 9, shield 500, laser at 30 m) and
  colossi (hp 3200, armor 16, shield 1500, energy cannon at 40 m, 3 m
  splash). They walk toward the Core and stop to fire at the nearest Colony
  unit or structure in range. A shield soaks hits first: light rounds
  (machine guns, Gatling guns, walker and rifle rounds, scatter, wire,
  claymores, bettys, claws, spit, flame, fire, exploding shot) count 1/50 against it, heavy rounds (autocannon, mortar,
  lance, heavy cannon, mines) in full, energy (lancer, arc projector, shock,
  laser and electric mines) 2.5x. Damage past the shield goes to the hull,
  where armor takes its value off each hit (at least 1/50 of the hit gets
  through). The shield regenerates after 3 s without a hit (25/s strider,
  60/s colossus). It flickers when hit and bursts when it goes down.
- Lancer (B, L; 260 ore, 60 crystals): energy beam, 44 m, 160 damage, 0.8
  shots/s. Arc projector (B, P; 220 ore, 40 crystals): 32 m, 55 damage in
  4 m, 1.2/s. Both need no ammunition. Heavy cannon (B, K;
  450 ore): 50 m (6 m minimum), 450 damage in 2.5 m, 0.3/s; 120-round
  magazine, 10 rounds a shot, fed by conveyor like the other guns. All
  three take gun upgrades and fire orders. Lancer and arc projector levels
  shorten the cooldown between shots instead of adding range (x1.15,
  x1.40, x1.65 the rate at levels 1 to 3).
- Gatling gun (B, Y; 280 ore): 30 m, 20 damage a round, 20 rounds/s,
  sweeps like the machine gun; 2000-round magazine, 2 rounds a shot.
  Flamethrower (B, F; 240 ore): 16 m, 4 bursts/s, 6 damage to every Hive
  unit within 1.4 m of the line from the nozzle to 3 m past the target, and
  sets them on fire; 600-round magazine. Both take conveyor ammunition, gun
  upgrades and fire orders.
- Gatling in place: a machine gun's Y order (the price difference, at
  least 60 ore) rebuilds it as a Gatling gun where it stands, keeping its
  level, orders and ammunition; it keeps firing until the kit is fitted.
- Blueprints: Ctrl+C (or the Blueprint button), then drag a rectangle:
  every structure whose center is inside it, but the Core, is copied
  relative to the grid point nearest the middle. Ctrl+V (or Stamp) shows
  the copy at the mouse, green where a piece fits and red where it does
  not, with the piece count and ore; R turns it a quarter turn; click
  places every piece that fits as a construction site (Shift-click keeps
  stamping). Walls go down first, then guns and buildings, then conveyors.
  Stamped nodes that the stamped conveyors do not join to the Core get a
  conveyor to the nearest node that can feed them, as in Auto placement.
  Loaded ammunition is copied. The last copy is kept until the game closes.
- Groups of structures: double-click a structure to take every built one
  of its kind on screen. Upgrades (U, D, Y), ammunition (W), free fire and
  hold fire then go to all of them; the panel shows how many.
- Conveyor load overlay (L): each line of each conveyor is colored by the
  items per minute it delivers against the most it can carry (grey idle, blue to
  green to orange at its limit) and red when items have waited at its end
  at least 30% of the last few seconds (backed up: whatever it feeds is
  full). Arrowheads show which way each line
  runs (amber ammunition, brown ore and crystals). The five busiest are labeled. The conveyor panel shows the same
  figures. At its limit: add a line (U) or speed (S); backed up: look
  downstream.
- Resource cells (top left, `game/scripts/resource_bar.gd`): ore, crystals,
  ammunition and power, each with the amount and its change over the last
  minute (power: MW free). Bars: ore toward the quota, rounds of
  magazine space, MW used of supply. Ammunition turns yellow below 50% and
  red below 25%. Hover a cell for details.
- Production panel (P): last minute and total per statistic, a bar per
  whole minute for the last 30 minutes, and capacity per minute of what is
  built: ore the drills can mine against ore the munitions plants can
  take, crystals, and rounds the plants can make against rounds every gun
  would use firing nonstop.
- Hub and conveyor filters (F) cycle anything, ore, crystals, ammunition,
  ore and crystals, ore and ammunition.
- Double autocannon: the autocannon's D order (180 ore) adds a second
  barrel, twice the rate of fire.
- Ammunition (machine gun, Gatling gun, autocannon; W on the command card
  cycles it): standard; chain shot (90% to the target and 60% to up to 2
  Hive units within 2.5 m behind it); exploding shot (80% to the target and
  50% to everything within 1.8 m); incendiary (70% to the target, sets Hive
  units within 1.2 m on fire). The three special types use 1.5 rounds a
  shot.
- Fire: a burning Hive unit takes 10 damage/s for 4 s. Every 0.5 s each
  touching Hive unit catches with a 25% chance, at most two hops from where
  the fire was started, so a dense swarm burns in patches and then goes
  out. A unit that burned cannot catch again for 6 s. The Ascendant does
  not burn.
- Wounds: hits that get past the shield leave holes in the unit sized to
  the caliber: small arms pock the plating, autocannon-class rounds
  (autocannon, walker gun, exploding shot, lancer, energy cannon) punch
  fist-sized holes, shells and charges tear larger ones.
- Sounds: every gun, blast and fire has a sound, generated by
  `tools/make_sounds.py` (numpy) into `game/sounds/`. Each sound plays at
  most every 0.06 to 0.35 s so massed guns read as one sound. Blasts leave
  scorch marks that fade over 30 s.
- Laser mine field (B, Z; 30 ore per mine): each mine fires a beam into the
  unit that sets it off, 400 energy damage. Electric mine field (B, Q; 20
  ore per mine): 90 energy damage to every Hive unit within 6 m. Same
  rectangle and spacing rules as the mine field; spent mines rearm for half
  their ore.
- Spawn escalation: every 5 minutes that spawning is on, wave sizes and
  the trickle grow by 1.5x (console `escalate`, launch `--escalate`). The
  top-left panel shows the current multiplier and the time to the next step.
- Wave curves (F6 opens the editor). A curve is a row of bars over a
  length of game time; each bar is the supply every wave launched in its
  slice spends, all spawn points together. Each wave's supply is split at
  random into Hive units: kinds are picked by their chance weights among
  those whose supply still fits (drone 1, breacher 3, warrior 10, tunneler
  20 including the 12 drones that surface with it). When a curve's time
  runs out it repeats, holds its last bar, or continues with another
  curve; "Next pass: raise by" adds a set supply, or the last bar's, to
  every bar of each later pass (0 becomes 100, then 200, ...).
  - Sections: joins (dots) split a curve. Drag a join to move it in time
    and supply; double-click to add one; right-click to remove one. Each
    section's tab: click for Rising, Falling or Plateau; mouse wheel for
    roughness; the padlock locks it. The diamond at a section's middle
    bends it. Randomize refills the unlocked sections with new random
    shapes that meet the joins. Smooth, Scale by %, and painting bars by
    dragging also work.
  - "Use this curve" saves and applies it now and in every new battle;
    "Scripted waves" goes back to the built-in waves. Curves and settings
    are in `user://wave_curves.json`.
- Sentry (difficulty in the wave editor; console `difficulty`, launch
  `--difficulty=`). Each wave unit remembers the closest it came to the
  Core. When a wave is over (all dead, or 150 s after launch), its score is
  the mean of 1 - closest / launch distance. Below 0.5 (beaten far out) the
  multiplier on later waves grows by up to 1 + up; above 0.8 (got close) it
  is divided by up to 1 + 0.4 x down. Off: no change. Easiest: up 0.25,
  down 4, limits 0.1-1.5. Easy: 0.5, 2, 0.25-2.5. Normal: 1, 1, 0.5-4.
  Hard: 1.6, 0.5, 0.75-6. Hardest: 2.5, 0.2, 0.9-10. The top-left panel
  shows the multiplier.
- Hive tactics (`crates/core/src/tactics.rs`; `[adapt]` in the tuning file).
  The Ascendant use them too. Waves take the shortest path to the Core. Each wave that is over adds
  1 - score (see Sentry) to a meter, divided by the number of nests: the
  farther from the Core it was stopped, the more. At `after` (0.4) the Hive
  responds and the meter starts again, counting only waves launched after
  the change. Responses:
  1. Change direction: waves walk through waypoints around the base and turn
     in from the side with the least fire on the way (60 to 150 degrees from
     the nests' own direction). After two flanks, the next change goes back
     to the shortest path. The trickle always takes the shortest path. A
     wave on a longer way has more than 150 s before it counts as over.
  2. Surge: each nest's next `surge_waves` (2) waves are larger, on top of
     the Sentry multiplier. Only after a change of direction, and only when
     the scores fell.

  The size of a response is proportional to how fast the scores fell. They
  are averaged over rounds of one wave per nest, surge waves left out.
  `drop` (0.15) is the fall from one round to the next that the design
  expects; r is the largest fall since the last response divided by `drop`.
  A surge is 1 + (`surge_size` - 1) x r times as large: 2.5 at r = 1, 4 at
  r = 2. Below r = 0.2 there is none, and the Hive changes direction. Above
  r = 1 a change of direction enlarges the next waves as well, by 1 +
  (`surge_size` - 1) x (r - 1). `surge_max` (5) is the limit of both.

  The alert log names each change; the top-left panel shows the attack in
  use and the meter. Difficulty Off turns tactics off. Console:
  `tactic direct|flank|surge`.
- Hive units launched together march as a clump: each keeps its place beside
  the others, leaders slow to as little as 60% until the rest catch up, and
  units stop short of or slide around the ones in front. They close up to
  their own path at rock, structures and near the Core.
- Fog of war: ground the colony has never seen is dark, ground seen before
  is dim, and only ground in sight now is lit. Hive units outside sight are
  not drawn. Colony units, structures and flares give sight; guns see as
  far as they shoot. Fog is off in debug mode (F8).
- Power, in megawatts (MW; `crates/core/src/power.rs`). The top-left panel
  shows MW used and supplied.
  - The colony lands with a nuclear reactor (50 MW). More comes from the
    generator the landing site suits (V, G): solar array on the open plain
    (10 MW, 150 ore), wind turbine at the canyon and the ridge (15 MW, 220
    ore), reactor on broken ground (50 MW, 1,000 ore). The site picker names
    it. Generators need no conveyor.
  - Everything placed has a load that counts from placement: machine gun,
    mortar, flamethrower, hub, depot, seismic sensor 1; autocannon, Gatling
    gun, small drill 2; heavy cannon 3; crystal drill, small factory 4;
    munitions plant 5; large drill, arc projector 6; lancer, medium factory
    8; large factory 14; conveyor 0.05 per meter and line; electrified wall
    0.2 per meter; laser mine 0.5, electric mine 0.25. Walls, trenches and
    explosive mines use none.
  - Something whose load does not fit the unused supply cannot be placed or
    upgraded. Conveyors always can: they also run without power.
  - Conveyors with full power move items 1.5x as fast and pack them 1.25x as
    close.
  - Short of power (a generator was lost, or many conveyors were laid):
    defenses get power first, then production, then conveyors. Energy weapons
    fire slower and energy mines and electrified walls hit weaker in
    proportion, seismic sensors stop below half; guns that fire ammunition
    are not affected. Drills, plants and factories slow in proportion.
    Conveyors drop toward their unpowered speed. Affected structures show
    LOW POWER.
  - Debug mode and the console's test bases have unlimited power.
- Supply reach: a site builds from the Core's store when the conveyor
  network joins it to the Core (a wall: when an end is within 4 m of a gun or
  building on the network), within 64 m of the Core, or from a built depot's
  ore stock within 32 m of the depot. Conveyors and depots build from the
  Core's store anywhere. Other sites show "not supplied" and the reach rings.
- Biomes (`crates/core/src/biome.rs`): each map has one, shown under the
  Core bar and on the site picker. It sets the ground shape, how much rock
  there is, the ground colors and the default craters:
  | Biome | Ground | Rock | Default craters |
  |---|---|---|---|
  | Cratered plain | low rolling, grey regolith | normal | medium |
  | Temperate forest | hills and valleys, grass on level ground | slightly less | none |
  | Rainforest | steeper hills, dark soil, dense grass | slightly less | none |
  | Desert | dunes across one wind direction, sand; red rock mesas | more | light |
  | Tundra | low rolling, grey-green with frost | slightly less | light |
  | Glacier | smooth ice; crevasses (impassable cracks, drawn 5 m deep) | much less | none |
- Craters: bowls 0.3 radius deep with a rim, radius 4 to 42 m (many small,
  few large), with pale ejecta around the rim. Light, medium and heavy are
  45, 130 and 340 per square kilometer (12, 34 and 89 on a 512 m map).
  They keep clear of landing sites, deposits and the Hive area.
- Water: the forests and tundra have lakes, the glacier frozen lakes
  (defaults: 12% temperate forest, 18% rainforest, 10% tundra and glacier,
  none in the cratered plain and desert). The level is set from that share
  of the ground, then kept 1.5 m below the map edge, so the actual share is
  about 1 to 9%. Landing sites, deposits and the Hive area are levelled at
  least 1.5 m above the water.
  - Open water: cells more than 0.6 m under water are impassable; shallower
    water is walkable. Where water would cut a site off from the Hive area,
    a straight walkable ford is cut through it; land the water cuts off
    entirely becomes rock.
  - Ice (glacier): the lake is filled flat to the level, walkable.
  - Nothing is built on water or ice ("on water") except conveyors, which
    cross up to 24 m of water with the deck 1 m above the surface on
    trestles ("too much water to bridge" past that). Over ice they lie on
    the ice.
  - Drawn as a surface tinted by depth (the shader reads the ground
    heights), with foam at the shore; lake beds are darker; ice is pale
    blue. The minimap shows water blue and ice pale blue.
- Forest: rainforest, temperate forest and tundra have trees (target cover
  55%, 32% and 8%; about 27%, 17% and 5% after exclusions). A moisture map
  (noise, low ground, nearness to water) picks the cells. No trees on rock,
  water, slopes over 0.5, or within 6 m of a landing site, deposit or the
  Hive area.
  - Units in forest move at 70% speed. Trees do not block paths.
  - Building on trees clears them (conveyors clear the cells along the run).
  - Drawn as instanced trees, one per forest cell: conifers and broadleaf
    (temperate), jungle trees and broadleaf (rainforest), small conifers
    (tundra). The minimap shows forest dark green.
- Terrain: hills, ridges and basins about 40 to 65 m from lowest to highest
  in the forests (about 12 to 30 m in the other biomes),
  with ground raised toward rock (talus) and no slope above 37 degrees
  (0.75 m rise per meter). Each landing site, deposit and the Hive area is
  levelled out to 52 m, blending into the hills over 45 m. The map edge
  settles to 2 m below zero to meet the backdrop.
- Conveyor decks lie on the ground and climb or fall at most 35 degrees
  (0.7 m per meter). Where the ground along the line is steeper, the
  conveyor zigzags sideways (turns up to 2.5 m off the line) so each leg
  keeps to 35 degrees; items follow the zigzag. Trestles are drawn where
  the deck is 0.35 m or more above the ground. The extra length of the
  zigzags (`zigzag` in the placement check, meters) is computed but costs
  nothing yet.
- Conveyor lines (`crates/core/src/lines.rs`): every conveyor has two lines
  side by side, one for ammunition and one for ore and crystals. Each
  carries 4 items/s (7.5 with full power) and backs up on its own. Each line runs whichever way
  the network needs, so one chain of conveyors takes ammunition out and
  brings ore back, and it does not matter which end was drawn first or where
  the chain was started.
  - Ammunition runs away from the munitions plants.
  - Ore and crystals run from the drills to the Core by the shortest way.
    Plants and depots get ore from the Core's store on the conveyors that
    leaves free, otherwise from drills.
  - A line runs one way at a time. A depot below half its ore target turns
    the lines from the Core toward it until it is stocked. A munitions
    plant beyond a drill line needs ore from a drill, or a second conveyor.
  - When a line turns, items nothing ahead takes any more go back to the
    Core's store (ammunition crates are dropped).
- Turrets are conveyor nodes. All of them, the lancer and arc projector
  included, pass on both lines. Size sets how much, per line (`[lines]` in
  the tuning file), and how many conveyors join:
  | Size | Turrets | Items/s per line | Conveyors |
  |---|---|---|---|
  | Small | machine gun, mortar | 4 | 4 |
  | Medium | autocannon, Gatling gun, flamethrower, lancer, arc projector | 8 | 6 |
  | Large | heavy cannon | 16 | 8 |
- Conveyor ports have no direction: the Core takes 16 conveyors, a hub 6
  (10, then 16 with upgrades), a munitions plant or depot 4, a large drill
  2, a small or crystal drill 1.
- Auto placement joins a drill to the nearest node that leads to the Core,
  turrets included.
- Conveyor crossings: a new conveyor that crosses a built one joins it
  through an interleaver, a hub placed at the crossing (paid from the store,
  built at once) that splits both conveyors so items pass between them. A
  crossing of a conveyor with a filter set, of conveyors from the same node,
  or within 5 m of a conveyor's end bridges over instead.
- Depots fill from conveyors up to a target stock of ore and ammunition
  crates, and hand crates to guns within 32 m that fall below 70%.
- Upgrades: guns and walls go to level 3, hubs to level 3 (10 then 16
  ports), conveyors to 4 times the items per line and speed 3. Each level adds
  15%, 40%, then 65% to the stats it raises. Crystals are paid when the
  upgrade is ordered; a builder carries the kit in, then the ore is drawn
  like a construction site's.
- Research at the Core, one topic at a time, levels 1 to 3 in 30, 60 and
  90 s. Turret topics cost 150, 300 and 500 crystals; wall and conveyor
  topics cost 300, 600 and 1,000 ore and no crystals. Research bonuses add to every structure's
  upgrade bonus.
- Combat robotics (Core, C) unlocks combat units; builder bots need none.
  Level 1: scouts and anti-swarm units (600 ore, 250 crystals, 120 s).
  Level 2: walkers (900 ore, 250 crystals, 120 s). Level 3: heavy walkers
  (1,200 ore, 400 crystals, 150 s). It uses the Core's one research slot.
  Factories can be built before their level is in; locked units show grey.
  Debug mode skips the locks.
- Unit costs: scout 80 ore, 10 crystals; anti-swarm unit 180 and 15; walker
  400 and 50; heavy walker 800 and 150. Medium factory 900 ore; large
  1,600 ore and 200 crystals. The walkers that land with the Core are free.
- Wall add-ons (one per wall): concertina wire slows the Hive by half and
  cuts it; obstacles slow it most and it paths around them; claymores fire
  outward once and bouncing betties burst once, and crew rearm them for 5
  ore each once the wall is quiet; an electrified wall shocks whatever
  strikes it.
- Walkers, anti-swarm units and heavy walkers carry ammunition. Below half,
  they take a crate from a depot within 32 m, or rounds from a gun within
  10 m.
- A depot's area shows UNDER CONSTRUCTION, NEEDS SUPPLY, or SELF-SUSTAINING
  (built, and ammunition arrives by conveyor or the stock is full).

## Far-zoom icons

Past about 200 m of camera distance, flat icons fade in over the models
(`game/scripts/far_icons.gd`):

- Defenses, cyan: circle = machine gun or Gatling, square = autocannon,
  big square = heavy cannon, half circle = mortar, triangle =
  flamethrower, diamond = lancer, diamond with a dot = arc projector.
  Unbuilt ones are dimmed.
- Colony units, green: chevron = walker, big chevron = heavy walker,
  small square = anti-swarm, dot = scout, crew or builder.
- Hive groups in sight, red: a circle sized by group size, with the count
  for groups of 5 or more.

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
| T then left click | patrol between where each unit stands and that point |
| G then left click a structure | guard it: stand by it, go after Hive units within 24 m of it |
| R (units selected) | retreat to the Core |
| M then left click | move there |
| Ctrl + number | make a control group of the selection (Shift + number adds to it) |
| Number | select that control group; press twice quickly to center the camera on it |
| Esc | clear the selection, or cancel an order waiting for a click |
| 1-4 or click a marker (before landing) | land at that site |
| B | defense and logistics menu: W wall, G machine gun, A autocannon, M mortar, L lancer, P arc projector, K heavy cannon, Y Gatling gun, F flamethrower, C conveyor, H hub, D depot, E seismic sensor, T trench, N mine field, Z laser mine field, Q electric mine field |
| V | mining and production menu: S small drill, L large drill, C crystal drill, P munitions plant, F small robotics factory, M medium, H heavy (large, also 200 crystals), G generator (solar array, wind turbine or reactor, by site) |
| | Both menus show as buttons on the command card (bottom right) with key and cost; unaffordable ones are grey with the reason in the tooltip. With nothing selected the card has B, V and X buttons. B or V while placing returns to that menu. |
| X | demolish mode (half the ore spent comes back) |
| Ctrl+C then left drag | copy the structures in the rectangle as a blueprint, then stamp it |
| Ctrl+V | stamp the last blueprint: R turns it, left click places it (Shift keeps stamping), Esc or right click leaves |
| Double-click a structure | also take every built structure of its kind on screen; orders go to all |
| L | conveyor load overlay |
| Left drag (wall, conveyor) | draw it; snaps to 15 degrees; wall ends snap to wall ends and guns, conveyor ends to buildings (within 3 m of the footprint; the end attaches at a free port on the facing side) and conveyor ends |
| Left drag (trench) | draw it from a 2 m grid point; snaps to 15 degrees |
| Left drag (mine field) | drag a rectangle; mouse wheel sets the mine spacing (2.5 to 8 m) |
| G / Ctrl (wall, conveyor) | snapping on or off / free angle while held |
| Left click (guns, buildings) | place it; a gun on a wall stands on top |
| Tab (guns, buildings) | Auto (also lays the conveyor to the nearest node) or Manual (node only) |
| R (guns) | turn the next gun 45 degrees |
| Esc / right click | leave build mode |
| Left click a structure | show it in the panel; its orders are on the command card below it (click a button or press its key; hover for what it does) |
| F / H (gun shown) | free fire / hold fire |
| A then drag around the gun (gun shown) | field of fire: the arc from where the drag starts to where it ends, out to the farthest point dragged |
| C then left click (gun shown) | cover point: targets near it come first |
| T then left click an enemy unit or another miner's structure (gun shown) | focus target |
| Right click another miner's structure (units selected) | attack it |
| W (machine gun, Gatling gun or autocannon shown) | next ammunition type |
| Y (machine gun shown) | Gatling gun: rebuild it as a Gatling gun in place |
| D (autocannon shown) | Double barrel: twice the rate of fire (180 ore) |
| S then left click (mortar shown) | fire at that spot, targets or not; Shift-click adds spots, Enter finishes |
| F / O (hub shown) | what passes (anything, ore, crystals, ammunition, ore and crystals, ore and ammunition) / split evenly or fill outputs in order |
| F (conveyor shown) | what it carries |
| Q / W, E / R (depot shown) | ore target -/+ 50, crate target -/+ 4 |
| Q / W / E (factory shown) | queue a unit: small factory builder bot, scout, anti-swarm unit; medium walker; large heavy walker. All but the builder bot need combat robotics research |
| C (factory shown) | cancel the last queued unit (its cost comes back) |
| U (gun, wall or hub shown) | upgrade one level |
| U / S (conveyor shown) | add a parallel line / raise its speed |
| W / O / C / E / Z (wall shown) | add-on: concertina wire, obstacles, claymores, bouncing betties, electrified |
| Backspace (structure shown) | cancel the upgrade in progress (its cost comes back) |
| R / D / A / W / S / E (Core shown) | research turret range, turret damage, turret health and armor, wall durability, conveyor speed, conveyor durability |
| C (Core shown) | research combat robotics: unlocks scouts and anti-swarm units, then walkers, then heavy walkers |
| Backspace (Core shown) | cancel the research in progress |
| E (units selected) | use abilities: walker Overdrive (double fire rate 6 s, 40 s cooldown), scout Sprint (double speed 5 s, 25 s), builder bot Emergency repair (structures within 12 m regain 30% health, 45 s) |
| F then left click (scouts selected) | Flare: lights up 20 m around a point within 80 m of the nearest ready scout for 15 s; 30 s cooldown |
| Q then left click (mortar shown) | Barrage: 8 shells within 5 m of the point over 3 s; needs shells in the magazine; 60 s cooldown |
| F1 | show or hide the guide (first expansion; in the Tutorial, the full guide) |
| Esc (nothing selected, no order or build mode waiting) / F10 | pause menu: resume, restart, main menu, quit |
| - / = | game speed down / up (1x to 3x; the HUD shows x2 and x3) |
| Space | move the camera to the latest alert |
| P | production statistics: last minute, since landing, per minute over the last 30 minutes, and capacity of what is built |
| F8 | debug mode: endless resources, instant construction |
| R (after defeat or leaving) | restart |
| `` ` `` | debug console |
| F3 | performance overlay and key help (hidden at start; `--overlay` shows it) |
| F6 | wave curve editor |
| F7 | battle report |
| F9 | wave of 2,000 drones |

### Debug console

```
spawn <kind> <count> [x z] [spread]   kinds: drone, breacher, warrior, tunneler, strider, colossus, walker, crew, ...
land <n>                              land at site n
debug on|off                          debug mode (F8)
fortress                              milestone 2 test base: wall ring, guns never run dry
wave <count>                          a wave of drones now, split over the spawn nodes
ascendant <n> [c]                     Ascendant wave now: n striders and c colossi, split over the spawn nodes
testline mg|energy                    milestone 6 test: 5 machine guns toward the nearest nest; energy adds
                                      2 lancers, 2 arc projectors and a heavy cannon (built, never run dry)
testgun <kind> [ammo]                 milestone 7 test: one built gun (machine_gun, gatling, autocannon,
                                      flamethrower, mortar, ...) toward the nearest nest,
                                      never runs dry; ammo: standard, chain, exploding, incendiary
nextwave <seconds>                    move the next scheduled wave to that many seconds from now
tactic direct|flank|surge             the Hive changes its attack now
difficulty <name>                     sentry: off, easiest, easy, normal, hard, hardest
escalate <minutes> [factor]           spawning grows by factor (1.5) every that many game minutes; 0: off
stress <count>                        remove all Hive, then wave <count>
spawning on|off                       scheduled spawning (trickle and waves)
kill hive|colony                      remove every unit of a side
speed 1|2|3                           game speed
threads <n>                           restart with n worker threads (0 = cores - 1)
```

### Launch arguments

Pass after `--` (or through `ARGS=` in make):
`--seed=N` (a map generated from seed N instead of the mission file; shown in the F3 overlay),
`--size=small|medium|large` and `--aliens=hive|ascendant` (with `--seed`),
`--threads=N`, `--wave=N`, `--nospawn` (scheduled spawning off),
`--site=N` (land at site N at once), `--debug` (debug mode), `--tutorial` (full guide, tutorial wave settings), `--title` (title menu), `--overlay` (F3 overlay at start),
`--fortress` (milestone 2 test base), `--pick` (with `--shot`/`--smoke`: stay
on the site picker; they land at site 1 otherwise),
`--cam=x,z,distance,yaw_deg`, `--escalate=minutes[,factor]`, `--difficulty=normal`, `--tactic=direct|flank|surge`,
`--tuning=PATH` (tuning file other than `game/data/tuning.toml`),
`--mission=PATH` (mission file other than `game/data/missions/first_mission.toml`),
`--shot=PATH --ticks=N` (screenshot and quit), `--smoke --ticks=N` (print
stats and quit).
