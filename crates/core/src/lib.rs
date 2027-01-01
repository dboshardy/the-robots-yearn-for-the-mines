//! Game core for The Robots Yearn for the Mines.
//!
//! All game state lives here as struct-of-arrays and advances on a fixed
//! 20 Hz tick. Per-unit work in a tick runs data-parallel on a rayon pool;
//! each stage reads the previous stage's output and writes its own arrays,
//! so no stage takes a lock, and results do not depend on the thread count.
//!
//! The crate has no Godot types. The front end talks to it through
//! [`runner::Runner`]: commands go in, [`snapshot::Snapshot`]s come out.

pub mod abilities;
pub mod ascendant;
pub mod biome;
pub mod blueprint;
pub mod command;
pub mod crossings;
pub mod economy;
pub mod fire;
pub mod flow;
pub mod fog;
pub mod foreman;
pub mod grid;
pub mod hive;
pub mod kinds;
pub mod lines;
pub mod map;
pub mod math;
pub mod miners;
pub mod mission;
pub mod muzzle;
pub mod power;
pub mod prey;
pub mod report;
pub mod runner;
pub mod sentry;
pub mod snapshot;
pub mod spawner;
pub mod structures;
pub mod tactics;
pub mod terrain;
pub mod threats;
pub mod tick;
pub mod tuning;
pub mod units;
pub mod upgrades;
pub mod victory;
pub mod waves;
pub mod weapons;
pub mod world;

/// Ticks per second of game time.
pub const TICK_HZ: u32 = 20;
/// Seconds of game time per tick.
pub const TICK_DT: f32 = 1.0 / TICK_HZ as f32;
