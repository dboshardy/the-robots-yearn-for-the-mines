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

/// When combat robotics levels 1 and 2 came in, in minutes (NaN: never).
type RoboticsTimes = [f32; 2];

/// Lands at `site`, places `guns` machine guns, then `drills` crystal drills
/// on the nearest crystals with a hub line back to the Core, and researches
/// combat robotics whenever it can be paid.
fn robotics_run(label: &str, site: usize, drills: usize, guns: usize) -> RoboticsTimes {
    use game_core::command::Command;
    use game_core::map::Resource;
    use game_core::math::V2;
    use game_core::structures::StructKind;
    use game_core::upgrades::Research;
    let m = mission::parse(include_str!(
        "../../../game/data/missions/first_mission.toml"
    ))
    .unwrap();
    let mut w = World::from_mission(&m);
    w.land(site);
    let st = w.map.sites[site].clone();
    let c = st.pos;
    let fwd = (w.map.hive_center - c).norm();
    let side = (w.deposits[st.deposit].pos - c).norm();
    // Places a structure near `p` with a conveyor to `to`; its position.
    let joined = |w: &mut World, kind, p: V2, to: V2| -> Option<V2> {
        (0..300).find_map(|k| {
            let q = p + V2::from_angle(k as f32 * 2.4) * (k as f32 * 0.04);
            let id = w.place(kind, q, q, fwd.angle()).ok()?;
            let q = w.structure(id)?.pos;
            if w.place(StructKind::Conveyor, q, to, 0.0).is_ok() {
                return Some(q);
            }
            w.apply(&Command::Demolish(id));
            None
        })
    };
    let mut prev = [-7.0, 7.0].map(|s| c + fwd * 16.0 + side * s);
    for g in 0..guns {
        let s = [-1.0, 1.0][g % 2] * (14.0 + 7.0 * (g / 2) as f32);
        let p = c + fwd * 16.0 + side * s;
        prev[g % 2] = joined(&mut w, StructKind::MachineGun, p, prev[g % 2]).expect("gun");
    }
    let near = |p: &V2| p.dist(c);
    let crystals = w
        .deposits
        .iter()
        .filter(|d| d.kind == Resource::Crystal)
        .map(|d| d.pos)
        .min_by(|a, b| near(a).total_cmp(&near(b)))
        .expect("crystals");
    let hops = (near(&crystals) / 36.0).ceil() as usize;
    let mut end = c;
    for h in 1..hops {
        let p = c.lerp(crystals, h as f32 / hops as f32);
        end = joined(&mut w, StructKind::Hub, p, end).expect("hub");
    }
    for _ in 0..drills {
        joined(&mut w, StructKind::CrystalDrill, crystals, end).expect("crystal drill");
    }
    let mut times = [f32::NAN; 2];
    while !w.won && !w.defeated && times[1].is_nan() {
        step(&mut w);
        w.start_research(Research::Robotics);
        for (l, t) in times.iter_mut().enumerate() {
            if t.is_nan() && w.research.level[Research::Robotics as usize] as usize > l {
                *t = w.tick as f32 / 1200.0;
            }
        }
    }
    eprintln!(
        "{label}: robotics levels at {times:.1?} min; stopped at {:.1} min, victory {:?}, defeated {}",
        w.tick as f32 / 1200.0,
        w.victory,
        w.defeated
    );
    // The opening waves alone do not win: five rounds take about 10 minutes.
    let min = w.tick as f32 / 1200.0;
    assert!(
        w.victory != game_core::victory::Victory::Stability || min > 9.5,
        "{label}: Stability at {min:.1} min"
    );
    times
}

/// Combat units are a midgame step: about 10 minutes in with one crystal
/// drill behind a gun line, and not before the first waves even when
/// everything goes into them.
#[test]
#[ignore]
fn combat_robotics_waits_for_the_midgame() {
    std::thread::scope(|s| {
        // The canyon (site 4) needs a hand-laid line through its passes.
        for site in 0..3 {
            s.spawn(move || {
                let n = site + 1;
                let steady = robotics_run(&format!("site {n}, 8 guns, 1 drill"), site, 1, 8);
                assert!(steady[0] > 9.0, "site {n}: {steady:?}");
                robotics_run(&format!("site {n}, 4 guns, 2 drills"), site, 2, 4);
                let rush = robotics_run(&format!("site {n}, rush, 2 drills"), site, 2, 0);
                assert!(rush[0] > 6.0, "site {n}: {rush:?}");
                assert!(rush[1] > 9.0, "site {n}: {rush:?}");
            });
        }
    });
}
