//! Waves walk to the base as a clump, not in single file.
use game_core::command::Command;
use game_core::kinds::{Team, UnitKind};
use game_core::math::V2;
use game_core::mission;
use game_core::tactics::Tactic;
use game_core::tick::step;
use game_core::world::World;

/// Length along and width across the walking direction, meters (each four
/// standard deviations), of the living drones.
fn shape(w: &World) -> (f32, f32) {
    let u = &w.units;
    let ps: Vec<V2> = (0..u.len())
        .filter(|&i| u.team[i] == Team::Hive && u.kind[i] == UnitKind::Drone)
        .map(|i| u.pos[i])
        .collect();
    let n = ps.len().max(1) as f32;
    let c = ps.iter().fold(V2::ZERO, |a, p| a + *p) * (1.0 / n);
    let (mut xx, mut yy, mut xy) = (0.0f32, 0.0f32, 0.0f32);
    for p in &ps {
        let d = *p - c;
        xx += d.x * d.x / n;
        yy += d.y * d.y / n;
        xy += d.x * d.y / n;
    }
    let m = (xx + yy) * 0.5;
    let r = (((xx - yy) * 0.5).powi(2) + xy * xy).sqrt();
    (4.0 * (m + r).sqrt(), 4.0 * (m - r).max(0.0).sqrt())
}

#[test]
fn a_wave_crosses_the_first_mission_map_as_a_clump() {
    let m = mission::parse(include_str!(
        "../../../game/data/missions/first_mission.toml"
    ))
    .unwrap();
    for site in 0..3 {
        let mut w = World::from_mission(&m);
        w.land(site);
        w.apply(&Command::SetSpawning(false));
        let nest = w.spawner.nodes[0].pos;
        w.spawn_group(UnitKind::Drone, nest, 100, 19.0);
        for s in 1..=30 {
            for _ in 0..20 {
                step(&mut w);
            }
            if s < 20 || s % 10 != 0 {
                continue;
            }
            let u = &w.units;
            let ds: Vec<usize> = (0..u.len())
                .filter(|&i| u.kind[i] == UnitKind::Drone)
                .collect();
            assert!(ds.len() >= 95, "site {site}: {} drones left", ds.len());
            // Along the path: walking distance left, without the ends.
            let mut left: Vec<f32> = ds
                .iter()
                .map(|&i| w.core_field.dist_at(&w.terrain, u.pos[i]))
                .collect();
            left.sort_by(f32::total_cmp);
            let long = left[ds.len() - 6] - left[5];
            let (_, wide) = shape(&w);
            eprintln!("site {site} {s} s: {long:.0} m long, {wide:.0} m wide");
            assert!(long < 32.0, "site {site}, {s} s: {long} m long");
            assert!(wide > 12.0, "site {site}, {s} s: {wide} m wide");
            // Bodies do not overlap: at most a few pairs pressed together.
            let gap = UnitKind::Drone.stats().radius * 2.0 * 0.75;
            let pressed = ds
                .iter()
                .enumerate()
                .flat_map(|(k, &a)| ds[k + 1..].iter().map(move |&b| (a, b)))
                .filter(|&(a, b)| u.pos[a].dist(u.pos[b]) < gap)
                .count();
            assert!(pressed <= 3, "site {site}, {s} s: {pressed} pairs overlap");
        }
    }
}

/// On every site, a flanking wave gets around and into the base; nobody is
/// left behind circling a waypoint or a rock.
#[test]
fn a_flanking_wave_reaches_the_base_whole() {
    let m = mission::parse(include_str!(
        "../../../game/data/missions/first_mission.toml"
    ))
    .unwrap();
    for site in 0..4 {
        let mut w = World::from_mission(&m);
        w.land(site);
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Tactic(Tactic::Flank));
        w.apply(&Command::Wave(60));
        let route = w.tactics.route(w.tactics.current).expect("a way around");
        let direct = w.core_field.dist_at(&w.terrain, w.spawner.nodes[0].pos);
        assert!(route.length > direct, "site {site}");
        // Drones walk 6 m/s; the slack is for keeping together.
        let secs = route.length / 6.0 * 1.4;
        for _ in 0..(secs * 20.0) as usize {
            step(&mut w);
        }
        let u = &w.units;
        let behind = (0..u.len())
            .filter(|&i| u.kind[i] == UnitKind::Drone && u.pos[i].dist(w.core_pos) > 90.0)
            .count();
        assert_eq!(behind, 0, "site {site}: drones left behind");
    }
}
