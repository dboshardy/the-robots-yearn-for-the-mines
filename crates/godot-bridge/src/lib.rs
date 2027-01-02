//! Godot binding for the game core (godot-rust gdext).
//!
//! Exposes one class, `Battle`. GDScript starts it, sends commands, and each
//! frame calls `poll()`; when a new tick has finished it copies the render
//! buffers into MultiMeshes. No per-unit work happens on Godot's main thread.

use std::sync::Arc;
use std::time::Instant;

use game_core::abilities::Ability;
use game_core::command::Command;
use game_core::economy::{
    plan_link, plan_route, Link, SiteStatus, CORE_REACH, DEPOT_REACH, LINE_AMMO, LINE_RES,
};
use game_core::kinds::{Race, Team, UnitKind};
use game_core::map::MapSize;
use game_core::map::Resource;
use game_core::math::V2;
use game_core::mission::Mission;
use game_core::power::{load_of, upgrade_load_for};
use game_core::runner::{default_threads, Control, Runner};
use game_core::snapshot::{Snapshot, StructView, INSTANCE_FLOATS, ITEM_FLOATS};
use game_core::structures::{
    field_mines, field_rect, FireOrder, PlaceError, StructKind, MINE_SPACING, MINE_SPACING_MAX,
    MINE_SPACING_MIN,
};
use game_core::units::{Order, UnitId};
use game_core::upgrades::{upgrade_cost_for, Addon, Research, UpKind};
use game_core::weapons::{Ammo, WeaponKind};
use game_core::world::{check_place, Event};
use game_core::TICK_HZ;
use godot::prelude::*;

struct MinesExtension;

#[gdextension]
unsafe impl ExtensionLibrary for MinesExtension {}

#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct Battle {
    runner: Option<Runner>,
    snap: Option<Arc<Snapshot>>,
    /// When the current snapshot was first seen, for tick interpolation.
    seen_at: Option<Instant>,
    speed: u32,
    seed: i64,
    /// Name and fixed landing site of the running mission (see `start_mission`).
    mission: String,
    mission_site: i64,
    aliens: Option<Race>,
    other_miners: i64,
    paused: bool,
    base: Base<RefCounted>,
}

impl Battle {
    fn begin(&mut self, m: &Mission, threads: i64) {
        let threads = if threads <= 0 {
            default_threads()
        } else {
            threads as usize
        };
        // Dropping the old runner joins its thread before the new one starts.
        self.runner = None;
        self.runner = Some(Runner::start_mission(m, threads));
        self.snap = None;
        self.seen_at = None;
        self.speed = 1;
        self.paused = false;
        self.seed = m.seed as i64;
        self.mission = m.name.clone();
        self.mission_site = m.site as i64;
        self.aliens = Some(m.race());
        self.other_miners = m.other_miners() as i64;
    }
}

#[godot_api]
impl Battle {
    /// Floats per instance in `instance_buffer` (transform 12 + custom 4).
    #[constant]
    const INSTANCE_FLOATS: i64 = INSTANCE_FLOATS as i64;
    /// Floats per structure in `structures`.
    #[constant]
    const STRUCT_FLOATS: i64 = 51;
    /// Floats per blueprint piece (see `copy_blueprint`).
    #[constant]
    const PIECE_FLOATS: i64 = game_core::blueprint::PIECE_FLOATS as i64;
    #[constant]
    const REPORT_FLOATS: i64 = 9;
    /// Floats per item in `items_buffer` (transform 12 + color 4).
    #[constant]
    const ITEM_FLOATS: i64 = 16;
    /// Floats per event in `take_events`.
    #[constant]
    const EVENT_FLOATS: i64 = 10;

    /// Worker threads used when `start` is given 0: all cores but one.
    #[func]
    fn default_threads() -> i64 {
        default_threads() as i64
    }

    /// Starts a new battle on a small map generated from `seed`, its enemy
    /// too. `threads` <= 0 uses `default_threads()`.
    #[func]
    fn start(&mut self, seed: i64, threads: i64) {
        self.begin(&Mission::seeded(seed as u64), threads);
    }

    /// As `start`, on a map of `size` ("small", "medium" or "large") with
    /// `aliens` ("hive" or "ascendant"; "": from the seed). Returns false,
    /// and starts nothing, for any other name.
    #[func]
    fn start_map(&mut self, seed: i64, threads: i64, size: GString, aliens: GString) -> bool {
        let mut m = Mission::seeded(seed as u64);
        let Some(size) = MapSize::from_key(&size.to_string()) else {
            return false;
        };
        m.size = size;
        if !aliens.is_empty() {
            m.aliens = Race::alien_from_key(&aliens.to_string());
            if m.aliens.is_none() {
                return false;
            }
        }
        self.begin(&m, threads);
        true
    }

    /// The map sizes: `key`, `width` (meters), `sites` and `quota` each, from
    /// the tuning file.
    #[func]
    fn map_sizes() -> VarArray {
        let mut out = VarArray::new();
        for (size, s) in MapSize::ALL.into_iter().zip(&game_core::tuning::get().map) {
            out.push(
                &vdict! {
                    "key" => size.key(), "width" => s.half() * 2.0,
                    "sites" => s.sites as i64, "quota" => s.quota,
                }
                .to_variant(),
            );
        }
        out
    }

    /// The running map's enemy: "hive" or "ascendant".
    #[func]
    fn aliens(&self) -> GString {
        self.aliens
            .map_or_else(GString::new, |r| GString::from(r.key()))
    }

    /// Starts the battle a mission file describes (see
    /// `game_core::mission`). Returns the file's errors, one per line; with
    /// any error no battle starts.
    #[func]
    fn start_mission(&mut self, text: GString, threads: i64) -> PackedStringArray {
        let m = match game_core::mission::parse(&text.to_string()) {
            Ok(m) => m,
            Err(e) => return e.iter().map(|l| GString::from(l.as_str())).collect(),
        };
        self.begin(&m, threads);
        PackedStringArray::new()
    }

    /// The running mission's name; empty for a battle from a seed.
    #[func]
    fn mission_name(&self) -> GString {
        GString::from(self.mission.as_str())
    }

    /// The mission's fixed landing site (1 to 4), or 0 when the player picks.
    #[func]
    fn mission_site(&self) -> i64 {
        self.mission_site
    }

    /// The seed the running battle was started with.
    #[func]
    fn seed(&self) -> i64 {
        self.seed
    }

    /// Navigation cells per side of the map.
    #[func]
    fn terrain_n(&self) -> i64 {
        self.runner.as_ref().map_or(0, |r| r.terrain().n as i64)
    }

    /// Navigation cell size, meters.
    #[func]
    fn terrain_cell(&self) -> f32 {
        self.runner.as_ref().map_or(0.0, |r| r.terrain().cell)
    }

    /// Half the map side, meters. Cell (x, z) spans
    /// [-half + x * cell, -half + (x + 1) * cell] on each axis.
    #[func]
    fn terrain_half(&self) -> f32 {
        self.runner.as_ref().map_or(0.0, |r| r.terrain().half)
    }

    /// Render height of every cell corner, (n + 1)^2 values, row by row in z.
    /// Rock corners are lifted.
    #[func]
    fn terrain_heights(&self) -> PackedFloat32Array {
        self.runner
            .as_ref()
            .map_or_else(PackedFloat32Array::new, |r| {
                PackedFloat32Array::from(&r.terrain().render[..])
            })
    }

    /// Crater ejecta of every cell corner, 0 to 1, (n + 1)^2 values.
    #[func]
    fn terrain_tint(&self) -> PackedFloat32Array {
        self.runner
            .as_ref()
            .map_or_else(PackedFloat32Array::new, |r| {
                PackedFloat32Array::from(&r.terrain().tint[..])
            })
    }

    /// 1 for each cell with trees when the map was made, n^2 values.
    #[func]
    fn terrain_trees(&self) -> PackedByteArray {
        self.runner.as_ref().map_or_else(PackedByteArray::new, |r| {
            r.terrain().trees.iter().map(|b| u8::from(*b)).collect()
        })
    }

    /// 1 for each cell with trees now, n^2 values, row by row in z.
    #[func]
    fn trees(&self) -> PackedByteArray {
        self.snap.as_ref().map_or_else(PackedByteArray::new, |s| {
            s.trees.iter().map(|b| u8::from(*b)).collect()
        })
    }

    /// 1 for each cell under water or ice, n^2 values, row by row in z.
    #[func]
    fn terrain_wet(&self) -> PackedByteArray {
        self.runner.as_ref().map_or_else(PackedByteArray::new, |r| {
            r.terrain().wet.iter().map(|b| u8::from(*b)).collect()
        })
    }

    /// Water surface height; NaN when the map has no water.
    #[func]
    fn water_level(&self) -> f32 {
        self.runner
            .as_ref()
            .and_then(|r| r.terrain().water_level)
            .unwrap_or(f32::NAN)
    }

    /// True when the map's water is frozen (flat ice, walkable).
    #[func]
    fn water_frozen(&self) -> bool {
        self.runner.as_ref().is_some_and(|r| r.terrain().frozen)
    }

    /// The map's biome as its mission-file key ("cratered", "desert", ...).
    #[func]
    fn biome(&self) -> GString {
        self.runner
            .as_ref()
            .map_or_else(GString::new, |r| GString::from(r.map().biome.key()))
    }

    /// The map's biome as shown to the player ("Cratered plain", ...).
    #[func]
    fn biome_name(&self) -> GString {
        self.runner
            .as_ref()
            .map_or_else(GString::new, |r| GString::from(r.map().biome.name()))
    }

    /// Crater intensity: "none", "light", "medium" or "heavy".
    #[func]
    fn craters(&self) -> GString {
        self.runner
            .as_ref()
            .map_or_else(GString::new, |r| GString::from(r.map().craters.key()))
    }

    /// 1 for each rock cell, 0 for open ground, n^2 values, row by row in z.
    #[func]
    fn terrain_blocked(&self) -> PackedByteArray {
        self.runner.as_ref().map_or_else(PackedByteArray::new, |r| {
            r.terrain().blocked.iter().map(|b| u8::from(*b)).collect()
        })
    }

    /// Walkable ground height at (x, z).
    #[func]
    fn height_at(&self, x: f32, z: f32) -> f32 {
        self.runner
            .as_ref()
            .map_or(0.0, |r| r.terrain().height_at(V2::new(x, z)))
    }

    /// Conveyor deck from (ax, az) to (bx, bz) as points where it bends:
    /// 3 floats each (meters along the straight line, sideways offset to the
    /// left of the direction of travel, height). The deck lies on the
    /// ground and zigzags where the ground is steeper than 35 degrees.
    #[func]
    fn deck_path(&self, ax: f32, az: f32, bx: f32, bz: f32) -> PackedFloat32Array {
        self.runner
            .as_ref()
            .map_or_else(PackedFloat32Array::new, |r| {
                let p = r
                    .terrain()
                    .deck_path(V2::new(ax, az), V2::new(bx, bz))
                    .polyline();
                p.iter()
                    .flatten()
                    .copied()
                    .collect::<Vec<f32>>()
                    .as_slice()
                    .into()
            })
    }

    /// Enemy spawn node positions as (x, z).
    #[func]
    fn spawn_nodes(&self) -> PackedVector2Array {
        self.runner
            .as_ref()
            .map_or_else(PackedVector2Array::new, |r| {
                r.spawn_nodes()
                    .iter()
                    .map(|p| Vector2::new(p.x, p.y))
                    .collect()
            })
    }

    /// The battle report: `samples` (`REPORT_FLOATS` each: seconds since
    /// landing, ore, crystals, rounds in guns, ore mined, rounds made and
    /// rounds fired over the last minute, Colony units, Hive units),
    /// `every_s`, `duration_s`, `wave`, `ended`, `won`, `left`, `delivered`
    /// and `kept` (ore, once left), `defeated`,
    /// `kills` (weapon name to Hive units killed, most first), `hive_killed`
    /// and `colony_lost` (kind name to count), `sectors` (names),
    /// `lost_by_sector` and `belts_lost_by_sector`.
    #[func]
    fn report(&self) -> VarDictionary {
        let Some(s) = &self.snap else {
            return VarDictionary::new();
        };
        let r = &s.report;
        let mut samples = Vec::with_capacity(r.samples.len() * Self::REPORT_FLOATS as usize);
        for p in &r.samples {
            samples.extend_from_slice(&[
                p.t,
                p.ore,
                p.crystals,
                p.ammo,
                p.mined,
                p.made,
                p.fired,
                p.colony as f32,
                p.hive as f32,
            ]);
        }
        let mut kills: Vec<(WeaponKind, u32)> = (0..WeaponKind::COUNT)
            .filter_map(|k| WeaponKind::from_u8(k as u8).map(|w| (w, r.kills[k])))
            .filter(|(_, n)| *n > 0)
            .collect();
        kills.sort_by_key(|k| std::cmp::Reverse(k.1));
        let mut kd = VarDictionary::new();
        for (w, n) in kills {
            kd.set(w.name(), n as i64);
        }
        let by_kind = |a: &[u32]| {
            let mut d = VarDictionary::new();
            for k in UnitKind::ALL {
                if a[k as usize] > 0 {
                    d.set(k.name(), a[k as usize] as i64);
                }
            }
            d
        };
        let ints = |a: &[u32]| a.iter().map(|&n| n as i32).collect::<PackedInt32Array>();
        let sectors: PackedStringArray = (0..game_core::report::SECTORS)
            .map(|k| GString::from(game_core::report::sector_name(k)))
            .collect();
        let start = r.start_tick.unwrap_or(s.tick);
        let end = r.end_tick.unwrap_or(s.tick);
        vdict! {
            "samples" => &PackedFloat32Array::from(&samples[..]),
            "every_s" => r.every_s as i64,
            "duration_s" => end.saturating_sub(start) as f32 / TICK_HZ as f32,
            "wave" => r.wave as i64,
            "ended" => r.end_tick.is_some(),
            "won" => s.won,
            "left" => s.settled.is_some(),
            "delivered" => s.settled.map_or(0.0, |x| x.delivered),
            "kept" => s.settled.map_or(0.0, |x| x.kept),
            "defeated" => s.defeated,
            "kills" => &kd,
            "hive_killed" => &by_kind(&r.hive_killed),
            "colony_lost" => &by_kind(&r.colony_lost),
            "sectors" => &sectors,
            "lost_by_sector" => &ints(&r.lost_by_sector),
            "belts_lost_by_sector" => &ints(&r.belts_lost_by_sector),
        }
    }

    /// Hive nests: (x, z, HP fraction) each, HP 0 once destroyed.
    #[func]
    fn nests(&self) -> PackedVector3Array {
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.nests
                    .iter()
                    .map(|n| Vector3::new(n[0], n[1], n[2]))
                    .collect()
            })
    }

    /// Spawn nodes as the colony knows them: per node a dictionary with
    /// `x`, `z` (exact only when `seen`), `bearing` from the Core (radians,
    /// atan2 of z and x), `spread` (half-width of the arc it may come from;
    /// 0 when seen), `seen`, `next_wave_s`, `next_size` and
    /// `at_player` (false: its waves go for another miner).
    #[func]
    fn threats(&self) -> VarArray {
        let mut out = VarArray::new();
        if let Some(s) = &self.snap {
            for t in &s.threats {
                out.push(
                    &vdict! {
                        "x" => t.pos[0], "z" => t.pos[1], "bearing" => t.bearing,
                        "spread" => t.spread, "seen" => t.seen,
                        "next_wave_s" => t.next_wave_s, "next_size" => t.next_size as i64,
                        "at_player" => t.at_player,
                    }
                    .to_variant(),
                );
            }
        }
        out
    }

    /// Tunnels the colony knows about: dicts with head and exit (Vector3),
    /// error (exit circle radius), eta (seconds), detected (false: an
    /// undetected tunnel cracking the ground just before it opens).
    #[func]
    fn tunnels(&self) -> VarArray {
        let mut out = VarArray::new();
        if let Some(s) = &self.snap {
            for t in &s.tunnels {
                let v = |p: [f32; 3]| Vector3::new(p[0], p[1], p[2]);
                out.push(
                    &vdict! {
                        "id" => t.id as i64, "head" => v(t.head), "exit" => v(t.exit),
                        "error" => t.error, "eta" => t.eta, "detected" => t.detected,
                    }
                    .to_variant(),
                );
            }
        }
        out
    }

    /// Hive groups in sight: (x, z, count) each, largest first.
    #[func]
    fn hive_groups(&self) -> PackedVector3Array {
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.groups
                    .iter()
                    .map(|g| Vector3::new(g.at[0], g.at[1], g.count as f32))
                    .collect()
            })
    }

    /// Ids of every Colony unit in the current snapshot.
    #[func]
    fn colony_ids(&self) -> PackedInt64Array {
        self.snap.as_ref().map_or_else(PackedInt64Array::new, |s| {
            s.colony.iter().map(|c| c.id as i64).collect()
        })
    }

    /// Kind of every Colony unit (see `kind_name`), same order as `colony_ids`.
    #[func]
    fn colony_kinds(&self) -> PackedByteArray {
        self.snap.as_ref().map_or_else(PackedByteArray::new, |s| {
            s.colony.iter().map(|c| c.kind as u8).collect()
        })
    }

    /// Positions of every Colony unit, same order as `colony_ids`, between
    /// last tick and this one by `tick_alpha` (matches what is drawn).
    #[func]
    fn colony_positions(&self) -> PackedVector3Array {
        let a = self.tick_alpha();
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.colony
                    .iter()
                    .map(|c| {
                        let l = |k: usize| c.prev[k] + (c.pos[k] - c.prev[k]) * a;
                        Vector3::new(l(0), l(1), l(2))
                    })
                    .collect()
            })
    }

    /// Orders units to walk to (x, z). With `queue`, units already moving add
    /// it as their next waypoint.
    #[func]
    fn order_move(&self, ids: PackedInt64Array, x: f32, z: f32, queue: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::Order {
                units: to_ids(&ids),
                order: Order::Move(V2::new(x, z)),
                queue,
            });
        }
    }

    /// Orders units to hold ground where they stand.
    #[func]
    fn order_hold(&self, ids: PackedInt64Array) {
        if let Some(r) = &self.runner {
            r.command(Command::HoldHere {
                units: to_ids(&ids),
                leash: 4.0,
            });
        }
    }

    /// Builds the milestone 2 test base (Core, wall ring, many guns with
    /// endless ammunition) at the first site.
    #[func]
    fn fortress(&self) {
        if let Some(r) = &self.runner {
            r.command(Command::Fortress);
        }
    }

    /// The milestone 6 test line toward the nearest nest: machine guns, and
    /// with `energy` also lancers, arc projectors and a heavy cannon.
    #[func]
    fn test_line(&self, energy: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::TestLine(energy));
        }
    }

    /// The milestone 7 test gun: one built gun of `kind` toward the nearest
    /// nest, loaded with ammunition `ammo` (see `set_ammo`).
    #[func]
    fn test_gun(&self, kind: GString, ammo: i64) -> bool {
        let kind = StructKind::from_name(&kind.to_string()).filter(|k| k.weapon().is_some());
        let ammo = u8::try_from(ammo).ok().and_then(Ammo::from_u8);
        if let (Some(r), Some(kind), Some(ammo)) = (&self.runner, kind, ammo) {
            r.command(Command::TestGun(kind, ammo));
            return true;
        }
        false
    }

    /// Lands the colony at a site (index into `sites()`).
    #[func]
    fn land(&self, site: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Land(site.max(0) as usize));
        }
    }

    /// Debug mode: endless resources and instant construction.
    #[func]
    fn set_debug(&self, on: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::Debug(on));
        }
    }

    /// Queues a unit (by kind name) at a factory that builds it.
    #[func]
    fn queue_unit(&self, factory: i64, kind: GString) {
        let (Some(r), Some(kind)) = (&self.runner, UnitKind::from_name(&kind.to_string())) else {
            return;
        };
        r.command(Command::QueueUnit {
            factory: factory.max(0) as u32,
            kind,
        });
    }

    /// Unit kinds a factory kind builds.
    #[func]
    fn factory_units(kind: GString) -> PackedStringArray {
        StructKind::from_name(&kind.to_string())
            .map_or(&[][..], |k| k.builds())
            .iter()
            .map(|u| GString::from(u.name()))
            .collect()
    }

    /// Ore, crystals and seconds to build a unit.
    #[func]
    fn unit_cost(kind: GString) -> Vector3 {
        UnitKind::from_name(&kind.to_string()).map_or(Vector3::ZERO, |k| {
            let (o, c, t) = k.build_cost();
            Vector3::new(o, c, t)
        })
    }

    /// Combat robotics level a unit kind needs before a factory builds it
    /// (0: none).
    #[func]
    fn unit_robotics_level(kind: GString) -> i64 {
        UnitKind::from_name(&kind.to_string())
            .map_or(0, |k| game_core::upgrades::robotics_level(k) as i64)
    }

    /// Crystals to build a structure kind, on top of ore.
    #[func]
    fn crystal_cost(kind: GString) -> f32 {
        StructKind::from_name(&kind.to_string()).map_or(0.0, |k| k.crystal_cost())
    }

    /// Starts research on a topic (see `research_name`) at the Core.
    #[func]
    fn research(&self, topic: i64) {
        if let (Some(r), Some(t)) = (
            &self.runner,
            u8::try_from(topic).ok().and_then(Research::from_u8),
        ) {
            r.command(Command::Research(t));
        }
    }

    #[func]
    fn cancel_research(&self) {
        if let Some(r) = &self.runner {
            r.command(Command::CancelResearch);
        }
    }

    #[func]
    fn research_name(topic: i64) -> GString {
        u8::try_from(topic)
            .ok()
            .and_then(Research::from_u8)
            .map_or("", |t| t.name())
            .into()
    }

    /// Research: `levels` per topic, `active` topic or -1, `left` seconds,
    /// `ore`, `crystals` and `seconds` for each topic's next level.
    #[func]
    fn research_state(&self) -> VarDictionary {
        let Some(s) = &self.snap else {
            return VarDictionary::new();
        };
        let r = &s.research;
        let levels: PackedInt32Array = r.level.iter().map(|l| *l as i32).collect();
        let next = |i: usize| Research::ALL[i].cost(r.level[i] + 1);
        let ore: PackedFloat32Array = (0..Research::COUNT).map(|i| next(i).0).collect();
        let crystals: PackedFloat32Array = (0..Research::COUNT).map(|i| next(i).1).collect();
        let seconds: PackedFloat32Array = (0..Research::COUNT).map(|i| next(i).2).collect();
        vdict! {
            "levels" => &levels.to_variant(),
            "active" => r.active.map_or(-1, |(t, _)| t as i64),
            "left" => r.active.map_or(0.0, |(_, l)| l),
            "ore" => &ore.to_variant(),
            "crystals" => &crystals.to_variant(),
            "seconds" => &seconds.to_variant(),
        }
    }

    /// Why the power supply (or the site) does not allow placing `kind` with
    /// `mines` mines; `None` when it does.
    fn power_reason(s: &Snapshot, kind: StructKind, mines: usize) -> Option<String> {
        if !s.power.metered {
            return None;
        }
        if kind.is_generator() && s.generator.is_some_and(|g| g != kind) {
            return Some(PlaceError::WrongSite.as_str().into());
        }
        let mw = load_of(kind, 0.0, 1, Addon::None, mines);
        if s.power.fits(mw) {
            return None;
        }
        let free = (s.power.supply - s.power.used).max(0.0);
        Some(format!(
            "{}: needs {mw:.1} MW, {free:.1} MW free",
            PlaceError::NoPower.as_str()
        ))
    }

    fn up_kind(what: &str) -> Option<UpKind> {
        match what {
            "level" => Some(UpKind::Level),
            "speed" => Some(UpKind::Speed),
            "tier" => Some(UpKind::Tier),
            other => Addon::ALL
                .iter()
                .find(|a| a.name() == other || Self::addon_key(**a) == other)
                .map(|a| UpKind::Addon(*a)),
        }
    }

    fn addon_key(a: Addon) -> &'static str {
        match a {
            Addon::None => "none",
            Addon::Concertina => "concertina",
            Addon::Obstacles => "obstacles",
            Addon::Claymore => "claymore",
            Addon::Betty => "betty",
            Addon::Electric => "electric",
        }
    }

    /// Orders an upgrade: `what` is "level", "speed" (conveyors), or an
    /// add-on key (concertina, obstacles, claymore, betty, electric).
    #[func]
    fn upgrade(&self, id: i64, what: GString) {
        if let (Some(r), Some(what)) = (&self.runner, Self::up_kind(&what.to_string())) {
            r.command(Command::Upgrade {
                id: id as u32,
                what,
            });
        }
    }

    /// Loads a gun with an ammunition type by number (0 standard, 1 chain
    /// shot, 2 exploding, 3 incendiary); guns that take only standard ignore it.
    #[func]
    fn set_ammo(&self, id: i64, ammo: i64) {
        let ammo = u8::try_from(ammo).ok().and_then(Ammo::from_u8);
        if let (Some(r), Some(ammo)) = (&self.runner, ammo) {
            r.command(Command::SetAmmo {
                id: id as u32,
                ammo,
            });
        }
    }

    /// Ammunition type name by number (see `set_ammo`).
    #[func]
    fn ammo_name(ammo: i64) -> GString {
        u8::try_from(ammo)
            .ok()
            .and_then(Ammo::from_u8)
            .map_or("", |a| a.name())
            .into()
    }

    /// True if a structure kind's gun takes other ammunition than standard.
    #[func]
    fn takes_ammo_types(kind: GString) -> bool {
        StructKind::from_name(&kind.to_string())
            .and_then(|k| k.weapon())
            .is_some_and(Ammo::fits)
    }

    #[func]
    fn cancel_upgrade(&self, id: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::CancelUpgrade(id as u32));
        }
    }

    /// Ore and crystals for an upgrade on a structure (as for `upgrade`),
    /// or (-1, -1) if it cannot have it.
    #[func]
    fn upgrade_cost(&self, id: i64, what: GString) -> Vector2 {
        let none = Vector2::new(-1.0, -1.0);
        let (Some(s), Some(up)) = (&self.snap, Self::up_kind(&what.to_string())) else {
            return none;
        };
        let Some(v) = s.structures.iter().find(|v| v.id as i64 == id) else {
            return none;
        };
        let len = V2::new(v.a[0], v.a[1]).dist(V2::new(v.b[0], v.b[1]));
        upgrade_cost_for(v.kind, len, v.level, v.speed_level, v.addon, up)
            .map_or(none, |(o, c)| Vector2::new(o, c))
    }

    /// Add-on names by number (see `structures`).
    #[func]
    fn addon_name(addon: i64) -> GString {
        u8::try_from(addon)
            .ok()
            .and_then(Addon::from_u8)
            .map_or("", |a| a.name())
            .into()
    }

    /// Ammunition carried by each Colony unit, 0 to 1, in the order of
    /// `colony_ids`.
    #[func]
    fn colony_ammo(&self) -> PackedFloat32Array {
        self.snap
            .as_ref()
            .map_or_else(PackedFloat32Array::new, |s| {
                s.colony.iter().map(|c| c.ammo).collect()
            })
    }

    /// Per Colony unit, in the order of `colony_ids`: seconds until its
    /// ability is ready, seconds left of its effect, and seconds until a
    /// scout's next flare.
    #[func]
    fn colony_abilities(&self) -> PackedVector3Array {
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.colony
                    .iter()
                    .map(|c| Vector3::new(c.ability_cd, c.boost, c.flare_cd))
                    .collect()
            })
    }

    /// A scout throws a flare at a point within 80 m.
    #[func]
    fn flare(&self, id: i64, x: f32, z: f32) {
        if let Some(r) = &self.runner {
            r.command(Command::Flare {
                unit: UnitId::from_bits(id as u64),
                at: V2::new(x, z),
            });
        }
    }

    /// Fog of war, one byte per 4 m cell, row-major by z from (-half,
    /// -half): 0 unexplored, 1 explored, 2 visible. Empty when fog is off
    /// (before landing, debug mode).
    #[func]
    fn fog(&self) -> PackedByteArray {
        match &self.snap {
            Some(s) if !s.fog_off => PackedByteArray::from(&s.fog[..]),
            _ => PackedByteArray::new(),
        }
    }

    /// Fog cells per side, and the cell size in meters.
    #[func]
    fn fog_grid(&self) -> Vector2 {
        let n = self
            .snap
            .as_ref()
            .map_or(0, |s| (s.fog.len() as f32).sqrt() as usize);
        Vector2::new(n as f32, game_core::fog::FOG_CELL)
    }

    /// A unit kind's ability: `name` ("" for none), `cooldown` and
    /// `duration` in seconds.
    #[func]
    fn unit_ability(kind: GString) -> VarDictionary {
        let a = UnitKind::from_name(&kind.to_string()).and_then(Ability::of_unit);
        Self::ability_dict(a)
    }

    /// A structure kind's ability, as `unit_ability`.
    #[func]
    fn structure_ability(kind: GString) -> VarDictionary {
        let a = StructKind::from_name(&kind.to_string()).and_then(Ability::of_structure);
        Self::ability_dict(a)
    }

    fn ability_dict(a: Option<Ability>) -> VarDictionary {
        vdict! {
            "name" => a.map_or("", |a| a.name()),
            "cooldown" => a.map_or(0.0, |a| a.cooldown()),
            "duration" => a.map_or(0.0, |a| a.duration()),
        }
    }

    /// Each listed unit uses its ability if it has one and it is ready.
    #[func]
    fn use_ability(&self, ids: PackedInt64Array) {
        if let Some(r) = &self.runner {
            r.command(Command::Ability(to_ids(&ids)));
        }
    }

    /// A mortar's Barrage on a point in its range.
    #[func]
    fn barrage(&self, id: i64, x: f32, z: f32) {
        if let Some(r) = &self.runner {
            r.command(Command::Barrage {
                id: id as u32,
                at: V2::new(x, z),
            });
        }
    }

    /// Queues a builder bot at a factory.
    #[func]
    fn queue_bot(&self, factory: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::QueueUnit {
                factory: factory.max(0) as u32,
                kind: UnitKind::Bot,
            });
        }
    }

    /// Removes the last unit queued at a factory.
    #[func]
    fn cancel_unit(&self, factory: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::CancelUnit(factory.max(0) as u32));
        }
    }

    /// Landing sites: per site a dictionary with `x`, `z`, `style`, `blurb`,
    /// `approaches`, `open` (0..1), `hive_path` (m), `crystal_dist` (m),
    /// `ore_near`, `generator` (kind that can be built there), `richness`, `deposit_x`, `deposit_z`.
    #[func]
    fn sites(&self) -> VarArray {
        let mut out = VarArray::new();
        let Some(r) = &self.runner else {
            return out;
        };
        let m = r.map();
        for st in &m.sites {
            let d = &m.deposits[st.deposit];
            let crystal = if st.crystal_dist.is_finite() {
                st.crystal_dist
            } else {
                -1.0
            };
            let rec = vdict! {
                "x" => st.pos.x,
                "z" => st.pos.y,
                "style" => st.style.name(),
                "blurb" => st.style.blurb(),
                "approaches" => st.approaches as i64,
                "open" => st.open,
                "generator" => st.style.generator().name(),
                "hive_path" => st.hive_path,
                "crystal_dist" => crystal,
                "ore_near" => st.ore_near as i64,
                "richness" => d.richness,
                "deposit_x" => d.pos.x,
                "deposit_z" => d.pos.y,
            };
            out.push(&rec.to_variant());
        }
        out
    }

    /// Deposits: per deposit a dictionary with `kind` ("ore" or "crystal"),
    /// `x`, `z`, `radius`, `richness`.
    #[func]
    fn deposits(&self) -> VarArray {
        let mut out = VarArray::new();
        let Some(r) = &self.runner else {
            return out;
        };
        for d in &r.map().deposits {
            let kind = match d.kind {
                Resource::Ore => "ore",
                Resource::Crystal => "crystal",
            };
            let rec = vdict! {
                "kind" => kind,
                "x" => d.pos.x,
                "z" => d.pos.y,
                "radius" => d.radius,
                "richness" => d.richness,
            };
            out.push(&rec.to_variant());
        }
        out
    }

    /// The Hive area: (center x, center z, radius).
    #[func]
    fn hive_area(&self) -> Vector3 {
        self.runner.as_ref().map_or(Vector3::ZERO, |r| {
            let m = r.map();
            Vector3::new(m.hive_center.x, m.hive_center.y, m.hive_radius)
        })
    }

    /// Side of a kind's square footprint in meters (0 for walls and
    /// conveyors).
    #[func]
    fn footprint(kind: GString) -> f32 {
        StructKind::from_name(&kind.to_string())
            .map_or(0.0, |k| k.footprint() as f32 * game_core::terrain::NAV_CELL)
    }

    /// Reads a tuning file (see `game_core::tuning`) and makes it current.
    /// Returns the errors, one per line; with any error nothing changes.
    #[func]
    fn load_tuning(text: GString) -> PackedStringArray {
        match game_core::tuning::parse(&text.to_string()) {
            Ok(t) => {
                game_core::tuning::install(t);
                PackedStringArray::new()
            }
            Err(e) => e.iter().map(|l| GString::from(l.as_str())).collect(),
        }
    }

    /// MW one of a kind uses (conveyors: per meter; energy mine fields:
    /// per mine).
    #[func]
    fn power_load(kind: GString) -> f32 {
        StructKind::from_name(&kind.to_string()).map_or(0.0, |k| load_of(k, 1.0, 1, Addon::None, 1))
    }

    /// MW a built generator supplies (0 for other kinds).
    #[func]
    fn power_output(kind: GString) -> f32 {
        StructKind::from_name(&kind.to_string()).map_or(0.0, |k| k.power_output())
    }

    /// MW an upgrade adds to a structure's load (`what` as for `upgrade`).
    #[func]
    fn upgrade_power(&self, id: i64, what: GString) -> f32 {
        let (Some(s), Some(up)) = (&self.snap, Self::up_kind(&what.to_string())) else {
            return 0.0;
        };
        let Some(v) = s.structures.iter().find(|v| v.id as i64 == id) else {
            return 0.0;
        };
        let len = V2::new(v.a[0], v.a[1]).dist(V2::new(v.b[0], v.b[1]));
        upgrade_load_for(v.kind, len, v.level, v.addon, up)
    }

    /// Ore to build one of a kind (walls and conveyors: per meter).
    #[func]
    fn ore_cost(kind: GString) -> f32 {
        match StructKind::from_name(&kind.to_string()) {
            Some(StructKind::Wall) => game_core::tuning::get().wall_ore_per_m,
            Some(StructKind::Trench) => game_core::tuning::get().trench_ore_per_m,
            Some(k) if k.is_field() => k.mine_ore(),
            Some(StructKind::Conveyor) => game_core::tuning::get().belt_ore_per_m,
            Some(k) => k.ore_cost(),
            None => 0.0,
        }
    }

    /// Checks a conveyor from (ax, az) to (bx, bz) against the latest
    /// snapshot. Returns `ok`, `reason`, the snapped ends `ax`, `az`, `bx`,
    /// `bz`, `len`, `cost`, and `linked` (the end joins something).
    #[func]
    fn check_belt(&self, ax: f32, az: f32, bx: f32, bz: f32) -> VarDictionary {
        let (Some(r), Some(s)) = (&self.runner, &self.snap) else {
            return vdict! { "ok" => false, "reason" => "not running" };
        };
        match plan_route(
            r.terrain(),
            &s.cell_kind,
            &s.structures,
            V2::new(ax, az),
            V2::new(bx, bz),
        ) {
            Ok(route) => {
                let (first, last) = (&route[0], &route[route.len() - 1]);
                // Corner points of the run, ends included: x, z pairs.
                let mut points = PackedFloat32Array::new();
                points.push(first.a.x);
                points.push(first.a.y);
                for p in &route {
                    points.push(p.b.x);
                    points.push(p.b.y);
                }
                vdict! {
                    "ok" => true, "reason" => "",
                    "ax" => first.a.x, "az" => first.a.y, "bx" => last.b.x, "bz" => last.b.y,
                    "len" => route.iter().map(|p| p.len).sum::<f32>(),
                    "cost" => route.iter().map(|p| p.cost).sum::<f32>(),
                    "linked" => last.to != Link::None,
                    "zigzag" => route.iter().map(|p| r.terrain().deck_path(p.a, p.b).extra_length()).sum::<f32>(),
                    "points" => &points,
                }
            }
            Err(e) => vdict! {
                "ok" => false, "reason" => e.as_str(),
                "ax" => ax, "az" => az, "bx" => bx, "bz" => bz,
                "len" => V2::new(ax, az).dist(V2::new(bx, bz)), "cost" => 0.0, "linked" => false,
            },
        }
    }

    /// The conveyor Auto placement would lay for a new node of `kind` at
    /// (x, z): `ok`, ends `ax`, `az`, `bx`, `bz`, and `cost`.
    #[func]
    fn plan_link(&self, kind: GString, x: f32, z: f32) -> VarDictionary {
        let (Some(r), Some(s), Some(kind)) = (
            &self.runner,
            &self.snap,
            StructKind::from_name(&kind.to_string()),
        ) else {
            return vdict! { "ok" => false };
        };
        match plan_link(
            r.terrain(),
            &s.cell_kind,
            &s.structures,
            kind,
            V2::new(x, z),
        ) {
            Some(p) => vdict! {
                "ok" => true,
                "ax" => p.a.x, "az" => p.a.y, "bx" => p.b.x, "bz" => p.b.y,
                "cost" => p.cost,
            },
            None => vdict! { "ok" => false },
        }
    }

    /// Items on conveyors, `ITEM_FLOATS` each (transform, color), placed
    /// between the last tick and this one by `tick_alpha`.
    #[func]
    fn items_buffer(&self) -> PackedFloat32Array {
        let Some(s) = &self.snap else {
            return PackedFloat32Array::new();
        };
        let back = 1.0 - self.tick_alpha();
        let n = s.items.len() / ITEM_FLOATS;
        let mut out = Vec::with_capacity(n * 16);
        for it in s.items.as_chunks::<ITEM_FLOATS>().0 {
            let x = it[0] + it[3] * back;
            let z = it[2] + it[4] * back;
            let c: [f32; 4] = match it[5] as u8 {
                0 => [0.74, 0.45, 0.22, 1.0],
                1 => [0.62, 0.42, 0.92, 1.0],
                _ => [0.96, 0.66, 0.18, 1.0],
            };
            out.extend_from_slice(&[
                1.0,
                0.0,
                0.0,
                x,
                0.0,
                1.0,
                0.0,
                it[1] + 0.45,
                0.0,
                0.0,
                1.0,
                z,
                c[0],
                c[1],
                c[2],
                c[3],
            ]);
        }
        PackedFloat32Array::from(&out[..])
    }

    /// Items on conveyors in the current snapshot.
    #[func]
    fn item_count(&self) -> i64 {
        self.snap
            .as_ref()
            .map_or(0, |s| (s.items.len() / ITEM_FLOATS) as i64)
    }

    /// Items per minute a turret passes on, per line (0: not a turret).
    #[func]
    fn turret_line_rate(kind: GString) -> f32 {
        StructKind::from_name(&kind.to_string()).map_or(0.0, |k| k.line_rate() * 60.0)
    }

    /// Conveyors a structure of this kind takes, before upgrades.
    #[func]
    fn ports(kind: GString) -> i64 {
        StructKind::from_name(&kind.to_string()).map_or(0, |k| k.ports() as i64)
    }

    /// Structure kind names, indexed by kind number.
    #[func]
    fn struct_kind_name(kind: i64) -> GString {
        u8::try_from(kind)
            .ok()
            .and_then(StructKind::from_u8)
            .map_or("", |k| k.name())
            .into()
    }

    /// Every structure, `STRUCT_FLOATS` floats each: id, kind, x, y, z,
    /// start x, z, end x, z (walls and conveyors), facing, aim, last tick's
    /// aim, HP fraction, 1 if standing on a wall, 1 if built, construction
    /// progress, status (see `status_name`), magazine fill, conveyors
    /// that can still join it, which way a conveyor's lines run (ammunition
    /// + 3 x resources, each 0 back, 1 not in use, 2 from start to end),
    /// units queued, queue progress, items per minute on a conveyor's
    /// resource line, conveyor ends (1 nothing feeds the start + 2 the end leads
    /// nowhere), fire order (see `fire_order`), site status (see
    /// `site_name`), item bits let through (1 ore, 2 crystals, 4
    /// ammunition), 1 if a hub fills its outputs in order, depot ore and
    /// crates in stock, depot ore and crate targets, upgrade level, conveyor
    /// speed level, wall add-on (see `addon_name`), mines armed, mines,
    /// upgrade in progress (0 none, 1 level, 2 speed, 3 add-on), the add-on
    /// it fits, its progress, 1 if its kit is in place, seconds until its
    /// ability is ready, 1 while a barrage fires, mine field spacing,
    /// loaded ammunition, items per minute on a conveyor's ammunition
    /// line, the most one line can carry, the share of time the
    /// ammunition line and the resource line were backed up,
    /// the MW it uses, and for sites 1 if a conveyor is built from its end
    /// + 2 if a worker speeds the conveyor or hub up.
    #[func]
    fn structures(&self) -> PackedFloat32Array {
        let Some(s) = &self.snap else {
            return PackedFloat32Array::new();
        };
        Self::struct_floats(&s.structures)
    }

    /// The other miners' structures the player has seen, in the layout of
    /// `structures`.
    #[func]
    fn miner_structures(&self) -> PackedFloat32Array {
        let Some(s) = &self.snap else {
            return PackedFloat32Array::new();
        };
        Self::struct_floats(&s.miner_structures)
    }

    /// The other miners' bases, once landed: per miner a dictionary with
    /// `at` (Vector3, where its Core stands or stood), `level` (0 to 5),
    /// `found` (the player has seen it), `fallen` and `core_hp` (0 to 1).
    #[func]
    fn miners(&self) -> VarArray {
        let mut out = VarArray::new();
        for m in self.snap.iter().flat_map(|s| &s.miners) {
            out.push(
                &vdict! {
                    "at" => Vector3::new(m.at[0], m.at[1], m.at[2]),
                    "level" => m.level as i64,
                    "found" => m.found,
                    "fallen" => m.fallen,
                    "core_hp" => m.core_hp,
                }
                .to_variant(),
            );
        }
        out
    }

    fn struct_floats(views: &[StructView]) -> PackedFloat32Array {
        let mut out = Vec::with_capacity(views.len() * Self::STRUCT_FLOATS as usize);
        for v in views {
            out.extend_from_slice(&[
                v.id as f32,
                v.kind as u8 as f32,
                v.pos[0],
                v.pos[1],
                v.pos[2],
                v.a[0],
                v.a[1],
                v.b[0],
                v.b[1],
                v.yaw,
                v.aim,
                v.prev_aim,
                v.hp,
                if v.on_wall { 1.0 } else { 0.0 },
                if v.built { 1.0 } else { 0.0 },
                v.progress,
                v.status as u8 as f32,
                v.mag,
                v.free_ports as f32,
                // Ammunition line, resource line: 0 back, 1 not in use, 2
                // from start to end.
                ((v.flow[LINE_AMMO] + 1) + 3 * (v.flow[LINE_RES] + 1)) as f32,
                v.queue as f32,
                v.queue_t,
                v.rate[LINE_RES],
                (u8::from(v.start_free) + 2 * u8::from(v.end_free)) as f32,
                v.fire as f32,
                v.site as u8 as f32,
                v.filter as f32,
                if v.priority { 1.0 } else { 0.0 },
                v.stock_ore,
                v.stock_ammo as f32,
                v.target_ore as f32,
                v.target_ammo as f32,
                v.level as f32,
                v.speed_level as f32,
                v.addon as u8 as f32,
                v.mines_armed as f32,
                v.mines as f32,
                v.upgrading as f32,
                v.up_addon as u8 as f32,
                v.up_progress,
                if v.up_kit { 1.0 } else { 0.0 },
                v.ability_cd,
                if v.barrage { 1.0 } else { 0.0 },
                v.spacing,
                v.ammo as u8 as f32,
                v.rate[LINE_AMMO],
                v.max_rate,
                v.stall[LINE_AMMO],
                v.stall[LINE_RES],
                v.mw,
                (u8::from(v.from_end) + 2 * u8::from(v.helped)) as f32,
            ]);
        }
        PackedFloat32Array::from(&out[..])
    }

    /// Mortar shells in flight.
    #[func]
    fn shells(&self) -> PackedVector3Array {
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.shells
                    .iter()
                    .map(|p| Vector3::new(p[0], p[1], p[2]))
                    .collect()
            })
    }

    /// Events since the last call, `EVENT_FLOATS` floats each: type, sub,
    /// x0, y0, z0, x1, y1, z1, a, b. Types: 0 shot (sub weapon, from, to, a ammunition),
    /// 1 impact (sub weapon, at), 2 unit died (sub unit kind, at, a heading,
    /// b weapon), 3 structure died (sub kind, at, b id); both with x1 1 when it
    /// was another miner's, 4 melee strike (at),
    /// 5 ability used (sub: 0 overdrive, 1 sprint, 2 emergency repair, at),
    /// 6 flare lit (at), 7 wave launched (sub 1: at another miner, at, b units), ... 14 shield (sub 1 down, at, a radius, b
    /// fraction left), 15 a Hive unit burning (at, a its radius), 17 another
    /// miner's base found (at), 18 its Core destroyed (at, b structures
    /// taken over), 19 another miner's party comes into sight on its way to
    /// the player (at, b units).
    #[func]
    fn take_events(&self) -> PackedFloat32Array {
        let Some(r) = &self.runner else {
            return PackedFloat32Array::new();
        };
        let ev = r.take_events();
        let mut out = Vec::with_capacity(ev.len() * Self::EVENT_FLOATS as usize);
        for e in ev {
            let rec: [f32; 10] = match e {
                Event::Shot {
                    weapon,
                    from,
                    to,
                    ammo,
                } => [
                    0.0,
                    weapon as u8 as f32,
                    from[0],
                    from[1],
                    from[2],
                    to[0],
                    to[1],
                    to[2],
                    ammo as u8 as f32,
                    0.0,
                ],
                Event::Impact { weapon, at } => [
                    1.0,
                    weapon as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                Event::UnitDied {
                    kind,
                    side,
                    at,
                    heading,
                    weapon,
                } => [
                    2.0,
                    kind as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    other_miner(side),
                    0.0,
                    0.0,
                    heading,
                    weapon as u8 as f32,
                ],
                Event::MinerFound { at } => {
                    [17.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, 0.0]
                }
                Event::MinerRaid { at, count } => [
                    19.0,
                    0.0,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    count as f32,
                ],
                Event::MinerFallen { at, structures } => [
                    18.0,
                    0.0,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    structures as f32,
                ],
                Event::StructureDied { id, kind, side, at } => [
                    3.0,
                    kind as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    other_miner(side),
                    0.0,
                    0.0,
                    0.0,
                    id as f32,
                ],
                Event::Melee { at } => [4.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, 0.0],
                Event::Flare { at } => [6.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, 0.0],
                Event::WaveLaunched { at, count, prey } => [
                    7.0,
                    other_miner(prey),
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    count as f32,
                ],
                // 16 the Hive changed its attack (`Tactic` in [1], factor
                // on the next waves' size in [9]).
                Event::HiveTactic { tactic, at, size } => [
                    16.0,
                    tactic as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    size,
                ],
                Event::UnderAttack { id, kind, at } => [
                    8.0,
                    kind as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    id as f32,
                ],
                // 9 burrowed, 10 tunnel detected (eta in [9]), 11 surfaced,
                // 12 collapsed (count in [9]).
                Event::Burrowed { at } => [9.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, 0.0],
                Event::TunnelDetected { at, eta } => {
                    [10.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, eta]
                }
                Event::TunnelSurfaced { at, count } => [
                    11.0,
                    0.0,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    count as f32,
                ],
                Event::Shield {
                    at,
                    radius,
                    frac,
                    down,
                } => [
                    14.0,
                    if down { 1.0 } else { 0.0 },
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    radius,
                    frac,
                ],
                Event::Burning { at, size } => {
                    [15.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, size, 0.0]
                }
                Event::NestDestroyed { at, left } => [
                    13.0,
                    0.0,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    left as f32,
                ],
                Event::TunnelCollapsed { at, count } => [
                    12.0,
                    0.0,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    count as f32,
                ],
                Event::Ability { ability, at } => [
                    5.0,
                    ability as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
            };
            out.extend_from_slice(&rec);
        }
        PackedFloat32Array::from(&out[..])
    }

    /// Checks a placement against the latest snapshot. Returns `ok`,
    /// `reason` (empty when ok), the snapped center `x`, `z`, and for guns
    /// `on_wall`.
    #[func]
    fn check_place(&self, kind: GString, ax: f32, az: f32, bx: f32, bz: f32) -> VarDictionary {
        let (Some(r), Some(s)) = (&self.runner, &self.snap) else {
            return vdict! { "ok" => false, "reason" => "not running", "x" => ax, "z" => az };
        };
        let Some(kind) = StructKind::from_name(&kind.to_string()) else {
            return vdict! { "ok" => false, "reason" => "unknown kind", "x" => ax, "z" => az };
        };
        if s.cell_kind.is_empty() {
            return vdict! { "ok" => false, "reason" => "waiting for the map", "x" => ax, "z" => az };
        }
        let a = V2::new(ax, az);
        let b = V2::new(bx, bz);
        let cost = if kind == StructKind::Wall {
            (a.dist(b) * game_core::tuning::get().wall_ore_per_m).ceil()
        } else if kind == StructKind::Trench {
            (a.dist(b) * game_core::tuning::get().trench_ore_per_m).ceil()
        } else {
            kind.ore_cost()
        };
        match check_place(
            r.terrain(),
            &s.cell_kind,
            &s.belt_occ,
            &r.map().deposits,
            kind,
            a,
            b,
        ) {
            Ok((c, cells)) => {
                if let Some(why) = Self::power_reason(s, kind, 0) {
                    return vdict! { "ok" => false, "reason" => &GString::from(why.as_str()), "x" => c.x, "z" => c.y };
                }
                let wall = StructKind::Wall as u8;
                let on_wall = cells.iter().any(|&k| s.cell_kind[k] == wall);
                vdict! { "ok" => true, "reason" => "", "x" => c.x, "z" => c.y, "on_wall" => on_wall, "cost" => cost }
            }
            Err(e) => vdict! { "ok" => false, "reason" => e.as_str(), "x" => ax, "z" => az },
        }
    }

    /// Checks a mine field of `kind` dragged from (ax, az) to (bx, bz) with mines
    /// `spacing` meters apart (0: default). Returns `ok`, `reason`, the
    /// snapped corners `lo` and `hi`, `spacing`, `mines` (positions),
    /// and `cost`.
    #[func]
    fn check_field(
        &self,
        kind: GString,
        ax: f32,
        az: f32,
        bx: f32,
        bz: f32,
        spacing: f32,
    ) -> VarDictionary {
        let kind = StructKind::from_name(&kind.to_string())
            .filter(|k| k.is_field())
            .unwrap_or(StructKind::MineField);
        let (Some(r), Some(s)) = (&self.runner, &self.snap) else {
            return vdict! { "ok" => false, "reason" => "not running" };
        };
        if s.cell_kind.is_empty() {
            return vdict! { "ok" => false, "reason" => "waiting for the map" };
        }
        let sp = if spacing > 0.0 {
            spacing.clamp(MINE_SPACING_MIN, MINE_SPACING_MAX)
        } else {
            MINE_SPACING
        };
        let (a, b) = (V2::new(ax, az), V2::new(bx, bz));
        let (lo, hi) = field_rect(r.terrain(), a, b);
        let spots = field_mines(lo, hi, sp);
        let mines: PackedVector2Array = spots.iter().map(|p| Vector2::new(p.x, p.y)).collect();
        let cost = spots.len() as f32 * kind.mine_ore();
        let res = check_place(
            r.terrain(),
            &s.cell_kind,
            &s.belt_occ,
            &r.map().deposits,
            kind,
            a,
            b,
        );
        let reason = match res {
            Ok(_) => Self::power_reason(s, kind, spots.len()).unwrap_or_default(),
            Err(e) => e.as_str().to_string(),
        };
        let mw = load_of(kind, 0.0, 1, Addon::None, spots.len());
        vdict! {
            "ok" => reason.is_empty(), "reason" => &GString::from(reason.as_str()), "mw" => mw,
            "lo" => Vector2::new(lo.x, lo.y), "hi" => Vector2::new(hi.x, hi.y),
            "spacing" => sp, "mines" => &mines, "cost" => cost,
        }
    }

    /// A mine field's mines: (x, z, 1 armed / 0 spent) each.
    #[func]
    fn field_mines(&self, id: i64) -> PackedVector3Array {
        let Some(s) = &self.snap else {
            return PackedVector3Array::new();
        };
        let Some(v) = s
            .structures
            .iter()
            .find(|v| v.id as i64 == id && v.kind.is_field())
        else {
            return PackedVector3Array::new();
        };
        let lo = V2::new(v.a[0], v.a[1]);
        let hi = V2::new(v.b[0], v.b[1]);
        field_mines(lo, hi, v.spacing)
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let armed = !v.built || (v.mine_mask[k / 64] >> (k % 64)) & 1 == 1;
                Vector3::new(p.x, p.y, if armed { 1.0 } else { 0.0 })
            })
            .collect()
    }

    /// Builds a structure: walls from (ax, az) to (bx, bz), anything else at
    /// (ax, az) facing `yaw`. Returns false for an unknown kind.
    #[func]
    fn place(&self, kind: GString, ax: f32, az: f32, bx: f32, bz: f32, yaw: f32) -> bool {
        let (Some(r), Some(kind)) = (&self.runner, StructKind::from_name(&kind.to_string())) else {
            return false;
        };
        r.command(Command::Place {
            kind,
            a: V2::new(ax, az),
            b: V2::new(bx, bz),
            yaw,
        });
        true
    }

    /// Copies the structures whose centers lie in the rectangle between two
    /// ground points into a blueprint: `PIECE_FLOATS` floats a piece (kind,
    /// start x, z, end x, z relative to the anchor, facing or mine spacing,
    /// ammunition). The anchor is the grid point nearest the middle.
    #[func]
    fn copy_blueprint(&self, x0: f32, z0: f32, x1: f32, z1: f32) -> PackedFloat32Array {
        let Some(s) = &self.snap else {
            return PackedFloat32Array::new();
        };
        let pieces = game_core::blueprint::copy(&s.structures, V2::new(x0, z0), V2::new(x1, z1));
        let flat: Vec<f32> = pieces.iter().flat_map(|p| p.to_floats()).collect();
        PackedFloat32Array::from(&flat[..])
    }

    /// One blueprint piece turned `turns` quarter turns and anchored at (x,
    /// z) (snapped to the grid): kind name, start, end, facing (mine
    /// spacing for fields). Empty for a bad piece. For drawing the stamp.
    #[func]
    fn blueprint_piece(
        pieces: PackedFloat32Array,
        index: i64,
        x: f32,
        z: f32,
        turns: i64,
    ) -> VarDictionary {
        let n = game_core::blueprint::PIECE_FLOATS;
        let i = index.max(0) as usize * n;
        let f = pieces.as_slice();
        let Some(p) = f
            .get(i..i + n)
            .and_then(game_core::blueprint::Piece::from_floats)
        else {
            return VarDictionary::new();
        };
        let at = game_core::blueprint::snap(V2::new(x, z));
        let p = p.placed(at, turns.rem_euclid(4) as u8);
        vdict! {
            "kind" => p.kind.name(),
            "a" => Vector2::new(p.a.x, p.a.y),
            "b" => Vector2::new(p.b.x, p.b.y),
            "yaw" => p.yaw,
        }
    }

    /// Places a blueprint (see `copy_blueprint`) turned `turns` quarter
    /// turns, anchored at (x, z). Pieces that do not fit are left out.
    #[func]
    fn stamp(&self, pieces: PackedFloat32Array, x: f32, z: f32, turns: i64) -> bool {
        let Some(r) = &self.runner else {
            return false;
        };
        let pieces: Vec<game_core::blueprint::Piece> = pieces
            .as_slice()
            .chunks(game_core::blueprint::PIECE_FLOATS)
            .filter_map(game_core::blueprint::Piece::from_floats)
            .collect();
        r.command(Command::Stamp {
            pieces,
            at: V2::new(x, z),
            turns: turns.rem_euclid(4) as u8,
        });
        true
    }

    /// A gun's (minimum, maximum) range in meters; zero for other kinds.
    #[func]
    fn weapon_range(kind: GString) -> Vector2 {
        StructKind::from_name(&kind.to_string())
            .and_then(|k| k.weapon())
            .map_or(Vector2::ZERO, |w| {
                Vector2::new(w.stats().min_range, w.stats().range)
            })
    }

    /// Tunnel detection range of a seismic sensor, meters; zero for other kinds.
    #[func]
    fn sensor_range(kind: GString) -> f32 {
        match StructKind::from_name(&kind.to_string()) {
            Some(StructKind::Seismic) => game_core::hive::SENSOR_RANGE,
            _ => 0.0,
        }
    }

    #[func]
    fn demolish(&self, id: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Demolish(id.max(0) as u32));
        }
    }

    /// Leaves a won battle: the landlord takes the quota, the player keeps
    /// the rest. Ignored while `can_leave` in `stats()` is false.
    #[func]
    fn leave(&self) {
        if let Some(r) = &self.runner {
            r.command(Command::Leave);
        }
    }

    /// Turns scheduled enemy spawning (trickle and waves) on or off.
    #[func]
    fn set_spawning(&self, on: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::SetSpawning(on));
        }
    }

    /// Moves every spawn node's next scheduled wave to `secs` from now.
    #[func]
    fn wave_in(&self, secs: f32) {
        if let Some(r) = &self.runner {
            r.command(Command::WaveIn(secs));
        }
    }

    /// Spawning grows by `factor` every `minutes` of game time while it is
    /// on; 0 minutes turns escalation off.
    #[func]
    fn set_escalation(&self, minutes: f32, factor: f32) {
        if let Some(r) = &self.runner {
            r.command(Command::Escalation {
                every_s: minutes * 60.0,
                factor,
            });
        }
    }

    /// Sets the wave curves (see `game_core::waves`). Curve `k` is named
    /// `names[k]`, lasts `lengths_s[k]` seconds and has `bar_counts[k]`
    /// bars, taken in order from `bars`. `ends[k]`: 0 repeat, 1 hold, 2 + i
    /// continue with curve i. `weights`: chance of drone, breacher, warrior,
    /// tunneler when splitting supply. `carries[k]`: supply added to every
    /// bar of each pass after curve k runs out. An empty `names` goes back
    /// to the scripted waves.
    #[func]
    #[allow(clippy::too_many_arguments)]
    fn set_wave_plan(
        &self,
        names: PackedStringArray,
        lengths_s: PackedFloat32Array,
        bar_counts: PackedInt32Array,
        bars: PackedFloat32Array,
        ends: PackedInt32Array,
        weights: PackedFloat32Array,
        carries: PackedFloat32Array,
    ) {
        use game_core::waves::{EndRule, WaveCurve, WavePlan};
        let Some(r) = &self.runner else { return };
        if names.is_empty() {
            r.command(Command::WavePlan(None));
            return;
        }
        let bars = bars.as_slice();
        let mut at = 0usize;
        let mut curves = Vec::new();
        for k in 0..names.len() {
            let n = bar_counts.get(k).unwrap_or(0).max(0) as usize;
            let end = (at + n).min(bars.len());
            let rule = match ends.get(k).unwrap_or(0) {
                0 => EndRule::Repeat,
                1 => EndRule::Hold,
                i => EndRule::Next((i - 2).max(0) as usize),
            };
            curves.push(WaveCurve {
                name: names.get(k).map(|g| g.to_string()).unwrap_or_default(),
                length_s: lengths_s.get(k).unwrap_or(0.0),
                bars: bars[at..end].to_vec(),
                end: rule,
                carry: carries.get(k).unwrap_or(0.0),
            });
            at = end;
        }
        let mut w = WavePlan::DEFAULT_WEIGHTS;
        for (k, v) in weights.as_slice().iter().take(4).enumerate() {
            w[k] = v.max(0.0);
        }
        r.command(Command::WavePlan(Some(WavePlan { curves, weights: w })));
    }

    /// Sentry difficulty by name: off, easiest, easy, normal, hard,
    /// hardest. Returns false for an unknown name.
    #[func]
    fn set_difficulty(&self, name: GString) -> bool {
        let Some(d) = game_core::sentry::Difficulty::from_name(&name.to_string()) else {
            return false;
        };
        if let Some(r) = &self.runner {
            r.command(Command::Difficulty(d));
        }
        true
    }

    /// Makes the Hive change its attack now: direct, flank or surge.
    /// Returns false for an unknown name.
    #[func]
    fn hive_tactic(&self, name: GString) -> bool {
        let Some(t) = game_core::tactics::Tactic::from_name(&name.to_string()) else {
            return false;
        };
        if let Some(r) = &self.runner {
            r.command(Command::Tactic(t));
        }
        true
    }

    /// Supply cost of one unit of a Hive kind (0 for other kinds).
    #[func]
    fn supply(kind: GString) -> i64 {
        UnitKind::from_name(&kind.to_string()).map_or(0, |k| game_core::waves::supply(k) as i64)
    }

    /// Launches a wave of `count` units now, split over the spawn nodes.
    #[func]
    fn wave(&self, count: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Wave(count.clamp(0, 200_000) as u32));
        }
    }

    #[func]
    fn stop(&mut self) {
        self.runner = None;
        self.snap = None;
    }

    #[func]
    fn is_running(&self) -> bool {
        self.runner.is_some()
    }

    /// Fetches the latest snapshot. Returns true when a new tick finished
    /// since the last call, which is when render buffers should be re-uploaded.
    #[func]
    fn poll(&mut self) -> bool {
        let Some(r) = &self.runner else {
            return false;
        };
        let s = r.latest();
        let new = self.snap.as_ref().is_none_or(|old| old.tick != s.tick);
        if new {
            self.snap = Some(s);
            self.seen_at = Some(Instant::now());
        }
        new
    }

    /// How far the display is between the previous and the current tick, 0 to 1.
    #[func]
    fn tick_alpha(&self) -> f32 {
        let Some(t) = self.seen_at else {
            return 1.0;
        };
        let interval = 1.0 / (TICK_HZ * self.speed.max(1)) as f32;
        (t.elapsed().as_secs_f32() / interval).clamp(0.0, 1.0)
    }

    #[func]
    fn kind_count() -> i64 {
        UnitKind::COUNT as i64
    }

    #[func]
    fn kind_name(kind: i64) -> GString {
        u8::try_from(kind)
            .ok()
            .and_then(UnitKind::from_u8)
            .map_or("", |k| k.name())
            .into()
    }

    #[func]
    fn instance_count(&self, kind: i64) -> i64 {
        self.batch(kind).map_or(0, |b| b.count as i64)
    }

    /// MultiMesh buffer for one unit kind: per instance a 3D transform
    /// (12 floats) and custom data (dx, dz to the previous tick, HP fraction,
    /// heading change), zero-padded to `capacity` instances so a MultiMesh
    /// can keep its allocation while the unit count changes. Pass to
    /// `RenderingServer.multimesh_set_buffer`.
    #[func]
    fn instance_buffer(&self, kind: i64, capacity: i64) -> PackedFloat32Array {
        let Some(b) = self.batch(kind) else {
            return PackedFloat32Array::new();
        };
        let cap = (capacity.max(0) as usize).max(b.count);
        let mut a = PackedFloat32Array::from(&b.buffer[..]);
        a.resize(cap * INSTANCE_FLOATS);
        a
    }

    /// Timings and counts for the debug overlay.
    #[func]
    fn stats(&self) -> VarDictionary {
        let Some(s) = &self.snap else {
            return VarDictionary::new();
        };
        vdict! {
            "tick" => s.tick as i64,
            "tick_ms" => s.times.total,
            "grid_ms" => s.times.grid,
            "steer_ms" => s.times.steer,
            "integrate_ms" => s.times.integrate,
            "snapshot_ms" => s.snapshot_ms,
            "threads" => s.threads as i64,
            "colony_units" => s.colony_units as i64,
            "hive_units" => s.hive_units as i64,
            "speed" => self.speed as i64,
            "combat_ms" => s.times.combat,
            "core_hp" => s.core_hp,
            "defeated" => s.defeated,
            "structures" => s.structures.len() as i64,
            "spawning" => s.spawning,
            "next_wave_s" => s.next_wave_s,
            "spawn_scale" => s.spawn_scale,
            "next_escalation_s" => s.next_escalation_s,
            "escalate_every_s" => s.escalate_every_s,
            "escalate_factor" => s.escalate_factor,
            "plan_curve" => s.plan.map_or(-1, |p| p.0 as i64),
            "plan_t" => s.plan.map_or(0.0, |p| p.1),
            "plan_holding" => s.plan.is_some_and(|p| p.2),
            "plan_supply" => s.plan.map_or(0.0, |p| p.3),
            "difficulty" => s.difficulty.name(),
            "sentry_mult" => s.sentry_mult,
            "sentry_score" => s.sentry_score.unwrap_or(-1.0),
            "adapts" => s.adapts,
            "adapt" => s.adapt,
            "flanking" => s.flanking,
            "surge_waves" => s.surge_waves as i64,
            "surge_size" => s.surge_size,
            "adapt_rate" => s.adapt_rate,
            "ore" => s.ore,
            "crystals" => s.crystals,
            "power_metered" => s.power.metered,
            "power_supply" => s.power.supply,
            "power_used" => s.power.used,
            "power_share" => &PackedFloat32Array::from(&s.power.share[..]).to_variant(),
            "generator" => s.generator.map_or("", |k| k.name()),
            "ammo" => s.ammo,
            "ammo_cap" => s.ammo_cap,
            "other_miners" => self.other_miners,
            "landed" => s.landed.map_or(-1, |l| l as i64),
            "debug" => s.debug,
            "waves_sent" => s.waves_sent as i64,
            "items" => (s.items.len() / ITEM_FLOATS) as i64,
            "won" => s.won,
            "quota" => s.quota,
            "can_leave" => s.can_leave,
            "left" => s.settled.is_some(),
            "nests_left" => s.nests_left as i64,
            "nests_total" => s.nests.len() as i64,
            "prod_minute" => &PackedFloat32Array::from(&s.prod_minute[..]).to_variant(),
            "prod_total" => &PackedFloat32Array::from(&s.prod_total[..]).to_variant(),
            "prod_history" => &PackedFloat32Array::from(&s.prod_history[..]).to_variant(),
            "ratios" => &PackedFloat32Array::from(&s.ratios[..]).to_variant(),
        }
    }

    /// Site status names, indexed by the site status in `structures`.
    #[func]
    fn site_name(status: i64) -> GString {
        u8::try_from(status)
            .ok()
            .map_or("", |v| match v {
                1 => SiteStatus::SelfSustaining.name(),
                2 => SiteStatus::NeedsSupply.name(),
                3 => SiteStatus::UnderConstruction.name(),
                _ => "",
            })
            .into()
    }

    /// A gun's fire order: code (0 free fire, 1 hold fire, 2 focus target,
    /// 3 field of fire, 4 cover point, 5 fire at spot), name, and for a
    /// field: from, sweep (radians) and range; for cover: point; for spot:
    /// points.
    #[func]
    fn fire_order(&self, id: i64) -> VarDictionary {
        let order = self
            .snap
            .as_ref()
            .and_then(|s| s.fire_orders.iter().find(|(i, _)| *i as i64 == id))
            .map_or(FireOrder::Free, |(_, o)| o.clone());
        let mut d = vdict! {
            "code" => order.code() as i64,
            "name" => order.name(),
        };
        match order {
            FireOrder::Field { from, sweep, range } => {
                d.set("from", from);
                d.set("sweep", sweep);
                d.set("range", range);
            }
            FireOrder::Cover(p) => d.set("point", Vector2::new(p.x, p.y)),
            FireOrder::Spot { points, next } => {
                let pts: PackedVector2Array =
                    points.iter().map(|p| Vector2::new(p.x, p.y)).collect();
                d.set("points", &pts.to_variant());
                d.set("next", next as i64);
            }
            _ => {}
        }
        d
    }

    fn fire(&self, id: i64, order: FireOrder) {
        if let Some(r) = &self.runner {
            r.command(Command::FireOrder {
                id: id as u32,
                order,
            });
        }
    }

    /// Fire at any target in range.
    #[func]
    fn fire_free(&self, id: i64) {
        self.fire(id, FireOrder::Free);
    }

    /// Never fire.
    #[func]
    fn fire_hold(&self, id: i64) {
        self.fire(id, FireOrder::Hold);
    }

    /// Focus on the enemy unit nearest (x, z), within 6 m, else on another
    /// miner's structure there.
    #[func]
    fn fire_focus_at(&self, id: i64, x: f32, z: f32) {
        if let Some(r) = &self.runner {
            r.command(Command::FocusAt {
                id: id as u32,
                at: V2::new(x, z),
            });
        }
    }

    /// Only fire inside the wedge from angle `from` sweeping `sweep`
    /// radians, out to `range` meters. Angles follow unit headings:
    /// atan2(z, x).
    #[func]
    fn fire_field(&self, id: i64, from: f32, sweep: f32, range: f32) {
        self.fire(id, FireOrder::Field { from, sweep, range });
    }

    /// Prefer targets near (x, z).
    #[func]
    fn fire_cover(&self, id: i64, x: f32, z: f32) {
        self.fire(id, FireOrder::Cover(V2::new(x, z)));
    }

    /// Mortars: shell these points in turn.
    #[func]
    fn fire_spot(&self, id: i64, points: PackedVector2Array) {
        let points: Vec<V2> = points
            .as_slice()
            .iter()
            .map(|p| V2::new(p.x, p.y))
            .collect();
        self.fire(id, FireOrder::Spot { points, next: 0 });
    }

    /// Hub rule: item bits let through (1 ore, 2 crystals, 4 ammunition),
    /// and whether outputs fill in order instead of evenly.
    #[func]
    fn hub_rule(&self, id: i64, filter: i64, priority: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::HubRule {
                id: id as u32,
                filter: filter as u8,
                priority,
            });
        }
    }

    /// What a conveyor carries (item bits, as for `hub_rule`).
    #[func]
    fn belt_filter(&self, id: i64, filter: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::BeltFilter {
                id: id as u32,
                filter: filter as u8,
            });
        }
    }

    /// A depot's target stock: ore, and ammunition crates.
    #[func]
    fn depot_target(&self, id: i64, ore: i64, crates: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::DepotTarget {
                id: id as u32,
                ore: ore.clamp(0, u16::MAX as i64) as u16,
                ammo: crates.clamp(0, u16::MAX as i64) as u16,
            });
        }
    }

    /// Reach of the Core and of a depot, meters: sites within it build
    /// from their store.
    #[func]
    fn supply_reach() -> Vector2 {
        Vector2::new(CORE_REACH, DEPOT_REACH)
    }

    /// Whether a site of `kind` at (x, z) can build: the Core or a built
    /// depot in reach, or (with `linked`) the conveyor Auto placement lays
    /// joins it to a node on the network.
    #[func]
    fn in_reach(&self, kind: GString, x: f32, z: f32, linked: bool) -> bool {
        let (Some(r), Some(s)) = (&self.runner, &self.snap) else {
            return false;
        };
        if s.debug || matches!(kind.to_string().as_str(), "conveyor" | "depot") {
            return true;
        }
        let p = V2::new(x, z);
        if linked {
            if let Some(k) = StructKind::from_name(&kind.to_string()) {
                if let Some(plan) = plan_link(r.terrain(), &s.cell_kind, &s.structures, k, p) {
                    let other = match (plan.from, plan.to) {
                        (Link::Node(a), Link::Node(b)) => [a, b],
                        _ => [u32::MAX, u32::MAX],
                    };
                    if s.structures
                        .iter()
                        .any(|v| other.contains(&v.id) && v.on_net)
                    {
                        return true;
                    }
                }
            }
        }
        s.structures.iter().any(|v| {
            let at = V2::new(v.pos[0], v.pos[2]);
            match v.kind {
                StructKind::Core => at.dist(p) <= CORE_REACH,
                StructKind::Depot => v.built && at.dist(p) <= DEPOT_REACH,
                _ => false,
            }
        })
    }

    /// Patrol between where each unit stands and (x, z).
    #[func]
    fn order_patrol(&self, ids: PackedInt64Array, x: f32, z: f32) {
        if let Some(r) = &self.runner {
            let p = V2::new(x, z);
            r.command(Command::Order {
                units: to_ids(&ids),
                order: Order::Patrol {
                    a: p,
                    b: p,
                    back: false,
                },
                queue: false,
            });
        }
    }

    /// Guard a structure.
    #[func]
    fn order_guard(&self, ids: PackedInt64Array, structure: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Order {
                units: to_ids(&ids),
                order: Order::Guard {
                    id: structure as u32,
                    at: V2::ZERO,
                },
                queue: false,
            });
        }
    }

    /// Attack another miner's structure.
    #[func]
    fn order_attack(&self, ids: PackedInt64Array, structure: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Order {
                units: to_ids(&ids),
                order: Order::Attack {
                    id: structure as u32,
                    at: V2::ZERO,
                },
                queue: false,
            });
        }
    }

    /// Walk back to the Core.
    #[func]
    fn order_retreat(&self, ids: PackedInt64Array) {
        if let Some(r) = &self.runner {
            r.command(Command::Retreat(to_ids(&ids)));
        }
    }

    /// Each Colony unit's order: 0 idle, 1 move, 2 hold, 3 patrol, 4 guard, 5 attack,
    /// in the order of `colony_ids`.
    #[func]
    fn colony_orders(&self) -> PackedByteArray {
        self.snap.as_ref().map_or_else(PackedByteArray::new, |s| {
            s.colony.iter().map(|c| c.order).collect()
        })
    }

    /// Status names, indexed by status number (see `structures`).
    #[func]
    fn status_name(status: i64) -> GString {
        match status {
            0 => "ok",
            1 => "building",
            2 => "needs kit",
            3 => "no ore",
            4 => "no ammunition",
            5 => "low ammunition",
            6 => "no supply line",
            7 => "no input",
            8 => "output blocked",
            9 => "backed up",
            10 => "depleted",
            11 => "not connected",
            12 => "out of supply reach",
            13 => "short of power",
            14 => "no route out",
            15 => "waiting for the network",
            _ => "",
        }
        .into()
    }

    /// What a status means and how to clear it, indexed like `status_name`.
    #[func]
    fn status_help(status: i64) -> GString {
        match status {
            1 => "Under construction. Ore comes from the Core or a depot in reach.",
            2 => "Waiting for a worker to bring the builder kit from the Core or a depot.",
            3 => "The Core's store is out of ore. Mine more ore or cancel the build queue.",
            4 => "The magazine is empty, so the gun cannot fire. Connect a conveyor from a munitions plant or build a stocked depot within reach.",
            5 => "The magazine is below 30%. Ammunition arrives slower than it is used.",
            6 => "No conveyor brings ammunition and no stocked depot is in reach. Connect it to a munitions plant, the Core, or a hub on the ammunition line.",
            7 => "The munitions plant gets no ore. Connect a conveyor that brings ore from a drill or the Core.",
            8 => "Its output store is full because the conveyors leaving it are full. Whatever they feed is not taking items fast enough. Add another conveyor out, or follow the conveyor to its end and clear what is backed up there.",
            9 => "Items reach the far end and nothing there takes them. Connect the end to a building that uses these items.",
            10 => "The deposit is empty. Demolish the drill to get ore back and build on another deposit.",
            11 => "No conveyor connects it. Build a conveyor from it to the Core, a hub or a building that uses its output.",
            12 => "Neither the Core nor a depot is in reach to build from. Build a depot nearby, connected by conveyor.",
            13 => "The colony uses more megawatts than it generates. Build power plants or demolish other powered buildings.",
            14 => "Its output store is full and no conveyor leaving it carries its output to anything that takes it. Connect a conveyor from it to the Core, a hub, or a building that uses that item (ore and crystals to the Core or a plant, ammunition to guns or a depot).",
            15 => "Conveyors and hubs are built outward from the finished network. This one starts when the network reaches it.",
            _ => "",
        }
        .into()
    }

    /// Spawns `count` units of the named kind (see `kind_name`) in a disc of
    /// radius `spread` around (x, z). Returns false for an unknown kind.
    #[func]
    fn spawn(&self, kind: GString, x: f32, z: f32, count: i64, spread: f32) -> bool {
        let (Some(r), Some(kind)) = (&self.runner, UnitKind::from_name(&kind.to_string())) else {
            return false;
        };
        r.command(Command::Spawn {
            kind,
            center: V2::new(x, z),
            count: count.clamp(0, 200_000) as u32,
            spread: spread.max(0.0),
        });
        true
    }

    /// Removes every unit of a team: "colony" or "hive". Returns false otherwise.
    #[func]
    fn kill_team(&self, team: GString) -> bool {
        let team = match team.to_string().as_str() {
            "colony" => Team::Colony,
            "hive" => Team::Hive,
            _ => return false,
        };
        if let Some(r) = &self.runner {
            r.command(Command::KillTeam(team));
        }
        true
    }

    /// Stops or resumes the game. Commands sent while paused apply on resume.
    #[func]
    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(r) = &self.runner {
            r.send(Control::SetPaused(paused));
        }
    }

    #[func]
    fn is_paused(&self) -> bool {
        self.paused
    }

    /// Game speed: 1, 2 or 3.
    #[func]
    fn speed(&self) -> i64 {
        self.speed as i64
    }

    /// Sets the game speed: 1, 2 or 3.
    #[func]
    fn set_speed(&mut self, speed: i64) {
        self.speed = speed.clamp(1, 3) as u32;
        if let Some(r) = &self.runner {
            r.send(Control::SetSpeed(self.speed));
        }
    }
}

/// Event flag: 1 when `side` is another miner.
fn other_miner(side: u8) -> f32 {
    use game_core::miners::{ALIENS, PLAYER};
    f32::from(u8::from(side != PLAYER && side != ALIENS))
}

fn to_ids(ids: &PackedInt64Array) -> Vec<UnitId> {
    ids.as_slice()
        .iter()
        .map(|b| UnitId::from_bits(*b as u64))
        .collect()
}

impl Battle {
    fn batch(&self, kind: i64) -> Option<&game_core::snapshot::RenderBatch> {
        let i = usize::try_from(kind).ok()?;
        self.snap.as_ref()?.batches.get(i)
    }
}
