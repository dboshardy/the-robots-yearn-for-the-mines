//! Plays the first mission headless at full speed, no rendering: about
//! 20 minutes of game time in about 10 s (release build).
//! `make mission-sim` runs these (they are ignored by `cargo test`).
use game_core::mission;
use game_core::tick::step;
use game_core::world::World;

fn run(label: &str, mut w: World, max_min: f32) -> World {
    let max_ticks = (max_min * 60.0 * 20.0) as u64;
    let t0 = std::time::Instant::now();
    let mut last_min = 0;
    for _ in 0..max_ticks {
        step(&mut w);
        let min = (w.tick / 1200) as u32;
        if min != last_min {
            last_min = min;
            let hive = (0..w.units.len())
                .filter(|&i| w.units.kind[i].is_hive())
                .count();
            eprintln!(
                "{label} {min} min: ore {:.0} hive {hive} lost {} won {} defeated {} ({:.1}s)",
                w.bank.ore,
                w.structures_lost,
                w.won,
                w.defeated,
                t0.elapsed().as_secs_f32()
            );
        }
        if w.won || w.defeated {
            break;
        }
    }
    eprintln!(
        "{label} end at {:.1} min: won {} ({:?}) defeated {} in {:.1}s",
        w.tick as f32 / 1200.0,
        w.won,
        w.victory,
        w.defeated,
        t0.elapsed().as_secs_f32()
    );
    w
}

#[test]
#[ignore]
fn first_mission_without_building() {
    let m = mission::parse(include_str!(
        "../../../game/data/missions/first_mission.toml"
    ))
    .unwrap();
    let mut w = World::from_mission(&m);
    w.land(0);
    let w = run("idle", w, 60.0);
    // With only the landing base the Core falls once the waves grow.
    assert!(w.defeated, "the Core held for an hour with no building");
}

#[test]
#[ignore]
fn first_mission_with_a_gun_line_holds_longer() {
    use game_core::command::Command;
    use game_core::structures::StructKind;
    let m = mission::parse(include_str!(
        "../../../game/data/missions/first_mission.toml"
    ))
    .unwrap();
    let mut w = World::from_mission(&m);
    w.land(0);
    let site = w.map.sites[0].clone();
    let c = site.pos;
    let fwd = (w.map.hive_center - c).norm();
    let side = (w.deposits[site.deposit].pos - c).norm();
    let face = fwd.angle();
    // A line of machine guns beside the two that land, each joined to the last.
    let mut prev = [c + fwd * 16.0 - side * 7.0, c + fwd * 16.0 + side * 7.0];
    for k in 1..=4 {
        for (j, s) in [-1.0f32, 1.0].into_iter().enumerate() {
            let p = c + fwd * 16.0 + side * (s * (7.0 + 7.0 * k as f32));
            w.apply(&Command::Place {
                kind: StructKind::MachineGun,
                a: p,
                b: p,
                yaw: face,
            });
            w.apply(&Command::Place {
                kind: StructKind::Conveyor,
                a: prev[j],
                b: p,
                yaw: 0.0,
            });
            prev[j] = p;
        }
        for _ in 0..200 {
            step(&mut w);
        }
    }
    let built = w
        .structures
        .iter()
        .flatten()
        .filter(|s| s.kind == StructKind::MachineGun && s.eco.built)
        .count();
    eprintln!("machine guns built: {built}, ore {:.0}", w.bank.ore);
    assert_eq!(built, 10);
    let idle = run(
        "idle",
        {
            let mut i = World::from_mission(&m);
            i.land(0);
            i
        },
        60.0,
    );
    let w = run("guns", w, 60.0);
    assert!(w.won || w.defeated);
    // More guns hold longer.
    assert!(w.won || w.tick > idle.tick, "{} vs {}", w.tick, idle.tick);
}
