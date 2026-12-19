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
use crate::snapshot::Snapshot;
use crate::tick::step;
use crate::world::World;
use crate::TICK_HZ;

pub enum Control {
    Command(Command),
    /// Game speed multiplier: 1, 2 or 3.
    SetSpeed(u32),
}

pub struct Runner {
    tx: Sender<Control>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    threads: usize,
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
        let threads = threads.max(1);
        let (tx, rx) = channel();
        let latest = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let latest = latest.clone();
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("game-core".into())
                .spawn(move || run(seed, threads, rx, latest, stop))
                .expect("spawn game core thread")
        };
        Runner {
            tx,
            latest,
            stop,
            handle: Some(handle),
            threads,
        }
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
    seed: u64,
    threads: usize,
    rx: Receiver<Control>,
    latest: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<AtomicBool>,
) {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("game-worker-{i}"))
        .build()
        .expect("build worker pool");
    let mut world = World::new(seed);
    let mut speed = 1u32;
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        for c in rx.try_iter() {
            match c {
                Control::Command(cmd) => world.apply(&cmd),
                Control::SetSpeed(s) => speed = s.clamp(1, 3),
            }
        }
        let snap = pool.install(|| {
            let times = step(&mut world);
            Snapshot::build(&world, times, threads)
        });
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
    use crate::math::V2;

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
}
