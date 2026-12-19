//! Tick stage benchmarks at large unit counts, at 1 thread and at all cores.
//! These measure code speed only; they do not play battles.

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use game_core::command::Command;
use game_core::kinds::UnitKind;
use game_core::math::V2;
use game_core::tick::step;
use game_core::world::World;

fn world_with(n: u32) -> World {
    let mut w = World::new(7);
    for q in 0..4 {
        let a = q as f32 * std::f32::consts::FRAC_PI_2;
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::from_angle(a) * 110.0,
            count: n / 4,
            spread: 40.0,
        });
    }
    w
}

fn bench_tick(c: &mut Criterion) {
    let mut g = c.benchmark_group("tick");
    g.sample_size(20);
    let all = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    for &n in &[5_000u32, 20_000] {
        for &threads in &[1usize, all] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let mut w = world_with(n);
            g.bench_with_input(BenchmarkId::new(format!("{threads}t"), n), &n, |b, _| {
                b.iter(|| pool.install(|| step(&mut w)))
            });
        }
    }
    g.finish();
}

criterion_group!(benches, bench_tick);
criterion_main!(benches);
