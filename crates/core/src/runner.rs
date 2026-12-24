//! Runs the game core on its own thread at a fixed tick rate.
//!
//! The front end sends [`Control`] messages and reads the latest
//! [`Snapshot`]. Neither side ever waits on the other: commands queue up
//! until the next tick, and the snapshot is swapped in whole.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::command::Command;
use crate::math::V2;
use crate::snapshot::Snapshot;
use crate::terrain::Terrain;
use crate::tick::step;
use crate::world::{Event, World};
use crate::TICK_HZ;

/// Events kept for the front end when it falls behind; older ones drop.
pub const MAX_QUEUED_EVENTS: usize = 20_000;

pub enum Control {
    Command(Command),
    /// Game speed multiplier: 1, 2 or 3.
    SetSpeed(u32),
    /// Stop or resume ticking. Commands sent while paused wait and apply,
    /// in order, when play resumes.
    SetPaused(bool),
}

pub struct Runner {
    tx: Sender<Control>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
    events: Arc<Mutex<Vec<Event>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    threads: usize,
    terrain: Arc<Terrain>,
    spawn_nodes: Vec<V2>,
    map: Arc<crate::map::MapInfo>,
}

/// Worker threads to use when none is given: all cores but one, so the
/// main (render) thread keeps a core.
pub fn default_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .saturating_sub(1)
        .max(1)
}

impl Runner {
    pub fn start(seed: u64, threads: usize) -> Runner {
        Runner::start_mission(&crate::mission::Mission::seeded(seed), threads)
    }

    /// Starts the battle a mission file describes.
    pub fn start_mission(mission: &crate::mission::Mission, threads: usize) -> Runner {
        let threads = threads.max(1);
        let (tx, rx) = channel();
        let latest = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let events = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        // Built here so the front end can read the map before the first tick.
        let world = World::from_mission(mission);
        let terrain = world.terrain.clone();
        let spawn_nodes = world.spawner.nodes.iter().map(|n| n.pos).collect();
        let map = world.map.clone();
        let handle = {
            let latest = latest.clone();
            let events = events.clone();
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("game-core".into())
                .spawn(move || run(world, threads, rx, latest, events, stop))
                .expect("spawn game core thread")
        };
        Runner {
            tx,
            latest,
            events,
            stop,
            handle: Some(handle),
            threads,
            terrain,
            spawn_nodes,
            map,
        }
    }

    /// Landing sites, deposits and the Hive area. Fixed for the session
    /// (deposit amounts as generated).
    pub fn map(&self) -> &crate::map::MapInfo {
        &self.map
    }

    /// The battle map. Fixed for the session.
    pub fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    /// Where enemy spawn nodes sit.
    pub fn spawn_nodes(&self) -> &[V2] {
        &self.spawn_nodes
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    pub fn send(&self, c: Control) {
        // The core thread only stops when we drop, so a send cannot fail
        // while `self` is alive.
        let _ = self.tx.send(c);
    }

    pub fn command(&self, c: Command) {
        self.send(Control::Command(c));
    }

    /// Events since the last call, oldest first. Every tick's events are
    /// kept until taken (up to `MAX_QUEUED_EVENTS`), so effects are not lost
    /// when the front end draws fewer frames than the core ticks.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().expect("event lock"))
    }

    /// The most recent snapshot. Cheap: clones an `Arc`.
    pub fn latest(&self) -> Arc<Snapshot> {
        self.latest.lock().expect("snapshot lock").clone()
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run(
    mut world: World,
    threads: usize,
    rx: Receiver<Control>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
    events: Arc<Mutex<Vec<Event>>>,
    stop: Arc<AtomicBool>,
) {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("game-worker-{i}"))
        .build()
        .expect("build worker pool");
    let mut speed = 1u32;
    let mut paused = false;
    let mut held: Vec<Command> = Vec::new();
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        for c in rx.try_iter() {
            match c {
                Control::Command(cmd) if paused => held.push(cmd),
                Control::Command(cmd) => world.apply(&cmd),
                Control::SetSpeed(s) => speed = s.clamp(1, 3),
                Control::SetPaused(p) => {
                    paused = p;
                    if !p {
                        for cmd in held.drain(..) {
                            world.apply(&cmd);
                        }
                        next = Instant::now();
                    }
                }
            }
        }
        if paused {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let snap = pool.install(|| {
            let times = step(&mut world);
            Snapshot::build(&world, times, threads)
        });
        {
            let mut q = events.lock().expect("event lock");
            q.extend_from_slice(&snap.events);
            if q.len() > MAX_QUEUED_EVENTS {
                let extra = q.len() - MAX_QUEUED_EVENTS;
                q.drain(..extra);
            }
        }
        *latest.lock().expect("snapshot lock") = Arc::new(snap);

        let interval = Duration::from_secs_f64(1.0 / (TICK_HZ * speed) as f64);
        next += interval;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else if now - next > interval * 4 {
            // Fell far behind (slow tick or debugger pause): do not try to
            // catch up with a burst of ticks.
            next = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::UnitKind;

    #[test]
    fn runner_ticks_and_publishes_snapshots() {
        let r = Runner::start(9, 2);
        r.command(Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(50.0, 0.0),
            count: 100,
            spread: 10.0,
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let s = r.latest();
            if s.tick >= 3 && s.hive_units == 100 {
                assert_eq!(s.batches[UnitKind::Drone as usize].count, 100);
                break;
            }
            assert!(Instant::now() < deadline, "no snapshot with units");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn pause_stops_ticks_and_holds_commands() {
        let r = Runner::start(9, 2);
        let wait = |f: &dyn Fn(&Snapshot) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !f(&r.latest()) {
                assert!(Instant::now() < deadline, "timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait(&|s| s.tick >= 2);
        r.send(Control::SetPaused(true));
        std::thread::sleep(Duration::from_millis(60));
        let at = r.latest().tick;
        r.command(Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(50.0, 0.0),
            count: 10,
            spread: 5.0,
        });
        std::thread::sleep(Duration::from_millis(200));
        let s = r.latest();
        assert_eq!(s.tick, at, "ticked while paused");
        assert_eq!(s.hive_units, 0, "applied a command while paused");
        r.send(Control::SetPaused(false));
        wait(&|s| s.tick > at && s.hive_units == 10);
    }
}
