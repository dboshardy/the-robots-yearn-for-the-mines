//! What one landing site vein (the large deposit) pays for, from the tuning
//! file: `make budget`, or with `ARGS="medium"` / `ARGS="large"` for another
//! map size. Prices only; it plays no battle.

use game_core::economy::{ammo_per_shot, drill_rate, AMMO_PER_CRATE, BELT_SPEED, ITEM_GAP};
use game_core::kinds::UnitKind;
use game_core::map::MapSize;
use game_core::structures::StructKind;
use game_core::tuning;
use game_core::upgrades::Research;

fn main() {
    let size = match std::env::args().nth(1) {
        None => MapSize::Small,
        Some(a) => MapSize::from_key(&a).expect("one of small, medium, large"),
    };
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../game/data/tuning.toml");
    let text = std::fs::read_to_string(path).expect("game/data/tuning.toml");
    let t = tuning::parse(&text).unwrap_or_else(|e| panic!("{}", e.join("\n")));
    tuning::install(t);
    let t = tuning::get();

    let quota = t.map[size as usize].quota;
    let vein = quota * t.site_vein;
    let rate = drill_rate(StructKind::DrillLarge, vein);
    let small = drill_rate(StructKind::DrillSmall, vein);
    println!("## One large deposit, {} map: {vein:.0} ore\n", size.key());
    println!("Quota {quota:.0} ore. At richness 1 and full power:\n");
    println!("| Mined by | Ore per minute | Minutes to empty |\n|---|---|---|");
    for (name, r) in [("Large drill", rate), ("Small drill", small)] {
        println!("| {name} | {:.0} | {:.1} |", r * 60.0, vein / r / 60.0);
    }
    let belt = BELT_SPEED / ITEM_GAP;
    println!(
        "\nOne conveyor carries {:.0} ore a minute, {:.0} with full power.",
        belt * 60.0,
        belt * t.belt_powered_speed / t.belt_powered_gap * 60.0
    );

    let structures = |title: &str, pick: &dyn Fn(StructKind) -> bool| {
        println!("\n### {title}\n\n| | Ore | Crystals | Per deposit |\n|---|---|---|---|");
        for k in StructKind::ALL {
            let ore = t.struct_ore[k as usize];
            if ore > 0.0 && pick(k) {
                let cr = t.struct_crystals[k as usize];
                println!(
                    "| {} | {ore:.0} | {cr:.0} | {:.1} |",
                    label(k.name()),
                    vein / ore
                );
            }
        }
    };
    structures("Defense", &|k| k.weapon().is_some());
    println!("\n| By length or count | Ore | Per deposit |\n|---|---|---|");
    for (name, ore) in [
        ("Wall, m", t.wall_ore_per_m),
        ("Trench, m", t.trench_ore_per_m),
        ("Conveyor, m", t.belt_ore_per_m),
        ("Mine", t.mine_ore),
        ("Laser mine", t.laser_mine_ore),
        ("Arc mine", t.arc_mine_ore),
    ] {
        println!("| {name} | {ore:.0} | {:.0} |", vein / ore);
    }
    structures("Production, supply and power", &|k| k.weapon().is_none());

    println!("\n### Units\n\n| | Ore | Crystals | Per deposit |\n|---|---|---|---|");
    for k in UnitKind::ALL {
        let (ore, cr, _) = k.build_cost();
        if ore > 0.0 {
            println!(
                "| {} | {ore:.0} | {cr:.0} | {:.1} |",
                label(k.name()),
                vein / ore
            );
        }
    }

    println!(
        "\n### Ammunition\n\n1 ore makes {AMMO_PER_CRATE:.0} rounds: {:.0} rounds per deposit.\n",
        vein * AMMO_PER_CRATE
    );
    println!("| Gun, standard ammunition | Ore per minute firing | Gun-minutes per deposit | Damage per ore |");
    println!("|---|---|---|---|");
    for k in StructKind::ALL {
        let Some(w) = k.weapon() else { continue };
        let per_shot = ammo_per_shot(w) / AMMO_PER_CRATE;
        if per_shot > 0.0 {
            let s = w.stats();
            let per_min = s.rate * per_shot * 60.0;
            println!(
                "| {} | {per_min:.1} | {:.0} | {:.0} |",
                label(k.name()),
                vein / per_min,
                s.damage / per_shot
            );
        }
    }

    println!("\n### Research, levels 1 / 2 / 3\n\n| | Ore | Crystals | Share of a deposit, all levels |\n|---|---|---|---|");
    for r in Research::ALL {
        let c = [1, 2, 3].map(|l| r.cost(l));
        let ore: f32 = c.iter().map(|c| c.0).sum();
        println!(
            "| {} | {:.0} / {:.0} / {:.0} | {:.0} / {:.0} / {:.0} | {:.0}% |",
            label(r.name()),
            c[0].0,
            c[1].0,
            c[2].0,
            c[0].1,
            c[1].1,
            c[2].1,
            ore / vein * 100.0
        );
    }
}

/// "drill_large" as "Drill large".
fn label(name: &str) -> String {
    let s = name.replace('_', " ");
    s[..1].to_uppercase() + &s[1..]
}
