//! Mission map file: what one battle is played on and with.
//!
//! A mission names the map seed (terrain, deposits, landing sites and the
//! Hive area all come from it), the landing site if it is fixed, the
//! starting stock, the Hive's spawn settings and, if set,
//! where each nest stands. The first mission is
//! `game/data/missions/first_mission.toml`.
//!
//! The file uses the same TOML subset as the tuning file, plus quoted
//! strings and lists of numbers (`[1, 2, 4]`). Every key is optional: a
//! missing key keeps the value of a generated battle ([`Mission::seeded`]).
//! Unknown sections or keys and bad values are errors.
//!
//! `[hive]` takes `<kind>_from_wave` and `<kind>_per_drones` for every
//! enemy kind but drones and nests (breacher, warrior, tunneler, strider,
//! colossus): from that wave on, one per that many drones joins each wave.
//! `[ascendant]` takes the same keys for maps where the Ascendant are the
//! enemy; there `<kind>_per_striders` counts striders instead.

use crate::kinds::{Race, UnitKind};
use crate::map::MapSize;
use crate::math::V2;
use crate::spawner::SpawnConfig;

#[derive(Clone, Debug, PartialEq)]
pub struct Mission {
    pub name: String,
    /// Map seed.
    pub seed: u64,
    pub size: MapSize,
    /// The enemy; `None`: from the seed.
    pub aliens: Option<Race>,
    /// Landing site, from 1; 0 lets the player pick.
    pub site: usize,
    /// `None`: from the seed.
    pub biome: Option<crate::biome::Biome>,
    /// `None`: the biome's default.
    pub craters: Option<crate::biome::Craters>,
    /// Share of the ground under water, 0 to 0.4; `None`: the biome's
    /// default.
    pub water: Option<f32>,
    /// Ore the landlord takes from this map (see `World::quota`); `None`:
    /// the map size's in the tuning file.
    pub quota: Option<f32>,
    /// Other miners on the map, and the level of their bases (0 to 5);
    /// `None`: from the seed, within the map size's and the difficulty's
    /// range in the tuning file.
    pub miners: Option<u32>,
    pub miner_level: Option<u8>,
    pub start_ore: f32,
    pub start_crew: u32,
    pub start_walkers: u32,
    /// Waves when the enemy is the Hive, and when it is the Ascendant.
    pub hive: SpawnConfig,
    pub ascendant: SpawnConfig,
    /// Nest positions (x east, z south, meters from the map center). Empty:
    /// placed from the seed in the Hive area.
    pub nests: Vec<V2>,
}

impl Mission {
    /// A battle generated from a seed, as with `--seed`.
    pub fn seeded(seed: u64) -> Mission {
        Mission {
            name: String::new(),
            seed,
            size: MapSize::Small,
            aliens: None,
            site: 0,
            biome: None,
            craters: None,
            water: None,
            quota: None,
            miners: None,
            miner_level: None,
            start_ore: crate::economy::START_ORE,
            start_crew: 6,
            start_walkers: 4,
            hive: SpawnConfig::hive(),
            ascendant: SpawnConfig::ascendant(),
            nests: Vec::new(),
        }
    }

    /// Other miners on the map: as many as the file says, else from the seed
    /// within the map size's range. Each needs a landing site.
    pub fn other_miners(&self) -> u32 {
        let size = &crate::tuning::get().map[self.size as usize];
        let n = self.miners.unwrap_or_else(|| {
            let (lo, hi) = size.miners;
            let span = hi.max(lo) - lo + 1;
            lo + (crate::math::mix64(self.seed ^ 0x3173) >> 32) as u32 % span
        });
        n.min(size.sites as u32 - 1)
    }

    /// The map's enemy.
    pub fn race(&self) -> Race {
        self.aliens
            .unwrap_or_else(|| Race::alien_from_seed(self.seed))
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Num(f64),
    Str(String),
    List(Vec<f64>),
}

fn value(raw: &str) -> Result<Value, String> {
    let raw = raw.trim();
    if let Some(s) = raw.strip_prefix('"') {
        return s
            .strip_suffix('"')
            .map(|s| Value::Str(s.to_string()))
            .ok_or_else(|| "a string ends with \"".to_string());
    }
    if let Some(l) = raw.strip_prefix('[') {
        let l = l.strip_suffix(']').ok_or("a list ends with ]")?;
        let mut out = Vec::new();
        for p in l.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            out.push(
                p.parse::<f64>()
                    .map_err(|_| format!("\"{p}\" is not a number"))?,
            );
        }
        return Ok(Value::List(out));
    }
    raw.parse::<f64>()
        .map(Value::Num)
        .map_err(|_| format!("\"{raw}\" is not a number"))
}

/// Reads a mission file. Errors name their line.
pub fn parse(text: &str) -> Result<Mission, Vec<String>> {
    let mut m = Mission::seeded(0);
    let mut errors = Vec::new();
    let mut section = String::new();
    let mut nests: Vec<(usize, Option<f32>, Option<f32>)> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let at = n + 1;
        // A # inside a string is part of it.
        let mut quoted = false;
        let cut = raw
            .char_indices()
            .find(|&(_, c)| {
                quoted ^= c == '"';
                c == '#' && !quoted
            })
            .map_or(raw.len(), |(i, _)| i);
        let line = raw[..cut].trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('[') {
            match h.strip_suffix(']') {
                Some(h) => {
                    section = h.trim().to_string();
                    let ok = matches!(section.as_str(), "mission" | "start" | "hive" | "ascendant")
                        || section
                            .strip_prefix("nest.")
                            .is_some_and(|i| i.parse::<usize>().is_ok_and(|i| i >= 1));
                    if !ok {
                        errors.push(format!("line {at}: unknown section [{section}]"));
                        section = "?".into();
                    }
                }
                None => errors.push(format!("line {at}: a section header ends with ]")),
            }
            continue;
        }
        let Some((key, raw_v)) = line.split_once('=') else {
            errors.push(format!("line {at}: expected key = value"));
            continue;
        };
        let key = key.trim();
        let v = match value(raw_v) {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("line {at}: {key}: {e}"));
                continue;
            }
        };
        if section == "?" {
            continue;
        }
        if let Err(e) = set(&mut m, &mut nests, &section, key, v) {
            errors.push(format!("line {at}: {key}: {e}"));
        }
    }
    let size = crate::tuning::get().map[m.size as usize];
    if m.site > size.sites {
        errors.push(format!(
            "[mission] site: 0 (the player picks) or 1 to {}",
            size.sites
        ));
    }
    nests.sort_by_key(|n| n.0);
    for (i, x, z) in nests {
        match (x, z) {
            (Some(x), Some(z)) => {
                if x.abs().max(z.abs()) > size.half() {
                    errors.push(format!(
                        "[nest.{i}] must be within {} of the map center",
                        size.half()
                    ));
                }
                m.nests.push(V2::new(x, z));
            }
            _ => errors.push(format!("[nest.{i}] needs both x and z")),
        }
    }
    for h in [&mut m.hive, &mut m.ascendant] {
        if !m.nests.is_empty() {
            h.nodes_min = m.nests.len() as u32;
            h.nodes_max = m.nests.len() as u32;
        }
        if h.nodes_max < h.nodes_min {
            errors.push(format!("[{}] nodes_max is below nodes_min", h.race.key()));
        }
    }
    if errors.is_empty() {
        Ok(m)
    } else {
        Err(errors)
    }
}

fn num(v: &Value) -> Result<f64, String> {
    match v {
        Value::Num(n) if n.is_finite() && *n >= 0.0 => Ok(*n),
        Value::Num(_) => Err("must be 0 or more".into()),
        _ => Err("expected a number".into()),
    }
}

fn set(
    m: &mut Mission,
    nests: &mut Vec<(usize, Option<f32>, Option<f32>)>,
    section: &str,
    key: &str,
    v: Value,
) -> Result<(), String> {
    let unknown = || Err("unknown key".to_string());
    match section {
        "" => return Err("comes before any [section]".into()),
        "mission" => match key {
            "name" => match v {
                Value::Str(s) => m.name = s,
                _ => return Err("expected a quoted name".into()),
            },
            "seed" => m.seed = num(&v)? as u64,
            "site" => m.site = num(&v)? as usize,
            "size" => match v {
                Value::Str(s) => {
                    m.size = MapSize::from_key(&s).ok_or("one of small, medium, large")?
                }
                _ => return Err("expected a quoted map size".into()),
            },
            "aliens" => match v {
                Value::Str(s) => {
                    m.aliens = Some(Race::alien_from_key(&s).ok_or("one of hive, ascendant")?)
                }
                _ => return Err("expected a quoted race".into()),
            },
            "biome" => match v {
                Value::Str(s) => {
                    m.biome = Some(crate::biome::Biome::from_key(&s).ok_or_else(|| {
                        let keys: Vec<&str> =
                            crate::biome::BIOMES.iter().map(|b| b.key()).collect();
                        format!("one of {}", keys.join(", "))
                    })?)
                }
                _ => return Err("expected a quoted biome name".into()),
            },
            "craters" => match v {
                Value::Str(s) => {
                    m.craters = Some(
                        crate::biome::Craters::from_key(&s)
                            .ok_or("one of none, light, medium, heavy")?,
                    )
                }
                _ => return Err("expected a quoted crater intensity".into()),
            },
            "water" => {
                let w = num(&v)?;
                if !(0.0..=40.0).contains(&w) {
                    return Err("percent of the map under water, 0 to 40".into());
                }
                m.water = Some(w as f32 / 100.0);
            }
            "quota" => {
                let q = num(&v)? as f32;
                if q < 1.0 {
                    return Err("ore to deliver, 1 or more".into());
                }
                m.quota = Some(q);
            }
            "miners" => {
                let n = num(&v)? as u32;
                if n > crate::miners::MINERS_MAX {
                    return Err(format!("0 to {}", crate::miners::MINERS_MAX));
                }
                m.miners = Some(n);
            }
            "miner_level" => {
                let n = num(&v)?;
                if n > crate::miners::LEVEL_MAX as f64 {
                    return Err(format!("0 to {}", crate::miners::LEVEL_MAX));
                }
                m.miner_level = Some(n as u8);
            }
            _ => return unknown(),
        },
        "start" => match key {
            "ore" => m.start_ore = num(&v)? as f32,
            "crew" => m.start_crew = num(&v)? as u32,
            "walkers" => m.start_walkers = num(&v)? as u32,
            _ => return unknown(),
        },
        "hive" | "ascendant" => {
            let (h, per) = if section == "hive" {
                (&mut m.hive, "_per_drones")
            } else {
                (&mut m.ascendant, "_per_striders")
            };
            match key {
                "nodes_min" => h.nodes_min = (num(&v)? as u32).max(1),
                "nodes_max" => h.nodes_max = (num(&v)? as u32).max(1),
                "first_wave_s" => h.first_wave_s = num(&v)? as f32,
                "wave_interval_s" => h.wave_interval_s = (num(&v)? as f32).max(1.0),
                "jitter" => h.jitter = (num(&v)? as f32).min(0.9),
                "adapt" => h.adapt = num(&v)? != 0.0,
                "wave_sizes" => match v {
                    Value::List(l) if !l.is_empty() && l.iter().all(|x| *x >= 0.0) => {
                        h.wave_sizes = l.iter().map(|x| *x as u32).collect()
                    }
                    _ => return Err("expected a list of sizes, such as [1, 2, 4]".into()),
                },
                k if k.ends_with("_from_wave") || k.ends_with(per) => {
                    let (name, field) = k
                        .rsplit_once("_from_wave")
                        .map_or_else(|| (k.trim_end_matches(per), 2), |(n, _)| (n, 0));
                    let kind = mix_kind(name)
                        .filter(|k| *k != h.race.lead())
                        .ok_or("unknown unit kind")?;
                    let n = num(&v)? as u32;
                    if !h.mix.iter().any(|e| e.1 == kind) {
                        // Off until both keys are given: from no wave, one per 50.
                        h.mix.push((u32::MAX, kind, 50));
                    }
                    for e in h.mix.iter_mut().filter(|e| e.1 == kind) {
                        if field == 0 {
                            e.0 = n;
                        } else {
                            e.2 = n.max(1);
                        }
                    }
                }
                _ => return unknown(),
            }
        }
        s => {
            let i: usize = s.trim_start_matches("nest.").parse().unwrap_or(1);
            let x = match v {
                Value::Num(x) if x.is_finite() => x as f32,
                _ => return Err("expected a number".into()),
            };
            let e = match nests.iter_mut().position(|e| e.0 == i) {
                Some(p) => &mut nests[p],
                None => {
                    nests.push((i, None, None));
                    nests.last_mut().unwrap()
                }
            };
            match key {
                "x" => e.1 = Some(x),
                "z" => e.2 = Some(x),
                _ => return unknown(),
            }
        }
    }
    Ok(())
}

/// Enemy kinds that can join waves.
fn mix_kind(name: &str) -> Option<UnitKind> {
    UnitKind::from_name(name).filter(|k| k.is_hive() && !k.is_nest() && *k != UnitKind::Drone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_is_a_seeded_battle() {
        assert_eq!(parse("").unwrap(), Mission::seeded(0));
    }

    #[test]
    fn shipped_mission_parses() {
        let text = include_str!("../../../game/data/missions/first_mission.toml");
        match parse(text) {
            Ok(m) => assert!(!m.name.is_empty()),
            Err(e) => panic!("{}", e.join("\n")),
        }
    }

    #[test]
    fn tutorial_mission_parses() {
        let text = include_str!("../../../game/data/missions/tutorial.toml");
        let m = parse(text).unwrap_or_else(|e| panic!("{}", e.join("\n")));
        assert_eq!((m.site, m.nests.len()), (4, 2));
    }

    #[test]
    fn keys_set_the_mission() {
        let m = parse(
            "[mission]\nname = \"Test # one\" # comment\nseed = 42\nsite = 2\n\
             [start]\nore = 900\nwalkers = 2\n[hive]\nfirst_wave_s = 120\nwave_sizes = [3, 6, 12]\n\
             warrior_from_wave = 2\n[nest.2]\nx = -10\nz = 5\n[nest.1]\nx = 100\nz = -90\n",
        )
        .unwrap();
        assert_eq!(m.name, "Test # one");
        assert_eq!((m.seed, m.site), (42, 2));
        let b = parse("[mission]\nbiome = \"glacier\"\ncraters = \"heavy\"\n").unwrap();
        assert_eq!(b.biome, Some(crate::biome::Biome::Glacier));
        assert_eq!(b.craters, Some(crate::biome::Craters::Heavy));
        assert!(parse("[mission]\nbiome = \"swamp\"\n").is_err());
        assert_eq!(parse("[mission]\nwater = 20\n").unwrap().water, Some(0.2));
        assert!(parse("[mission]\nwater = 60\n").is_err());
        assert_eq!(
            parse("[mission]\nquota = 6000\n").unwrap().quota,
            Some(6000.0)
        );
        assert!(parse("[mission]\nquota = 0\n").is_err());
        assert_eq!((m.start_ore, m.start_walkers, m.start_crew), (900.0, 2, 6));
        assert_eq!(m.hive.first_wave_s, 120.0);
        assert_eq!(m.hive.wave_sizes, vec![3, 6, 12]);
        assert!(m
            .hive
            .mix
            .iter()
            .any(|e| e.1 == UnitKind::Warrior && e.0 == 2));
        assert_eq!(m.nests, vec![V2::new(100.0, -90.0), V2::new(-10.0, 5.0)]);
        assert_eq!((m.hive.nodes_min, m.hive.nodes_max), (2, 2));
    }

    #[test]
    fn errors_name_the_line() {
        let e = parse(
            "[mission]\nsite = 7\nname = 3\n[hive]\nwave_sizes = 4\n[nest.1]\nx = 3\n[moon]\nq = 1\n",
        )
        .unwrap_err();
        assert!(e[0].contains("quoted"), "{e:?}");
        assert!(e[1].contains("wave_sizes"), "{e:?}");
        assert!(e[2].contains("[moon]"), "{e:?}");
        assert!(e[3].contains("site: 0"), "{e:?}");
        assert!(e[4].contains("[nest.1] needs both"), "{e:?}");
        assert_eq!(e.len(), 5, "{e:?}");
    }

    #[test]
    fn size_and_aliens_set_the_map() {
        let m = parse(
            "[mission]\nsize = \"large\"\naliens = \"ascendant\"\nsite = 6\n\
             [ascendant]\nfirst_wave_s = 99\ncolossus_per_striders = 3\n\
             [nest.1]\nx = 500\nz = 0\n",
        )
        .unwrap();
        assert_eq!((m.size, m.race()), (MapSize::Large, Race::Ascendant));
        let mut w = crate::world::World::from_mission(&m);
        assert_eq!((w.terrain.half, w.map.sites.len()), (512.0, 6));
        assert_eq!(w.quota(), 20_000.0);
        assert_eq!(w.spawner.config.first_wave_s, 99.0);
        assert_eq!(w.spawner.config.mix, vec![(6, UnitKind::Colossus, 3)]);
        w.land(5);
        assert_eq!(w.deposits[w.map.sites[5].deposit].amount, 12_000.0);
        let gates = |w: &crate::world::World| {
            (0..w.units.len())
                .filter(|&i| w.units.kind[i] == UnitKind::Gate)
                .count()
        };
        assert_eq!((gates(&w), w.nests_total), (1, 1));
        // A large map has one or two other miners; the file can say.
        assert_eq!(w.bases.len() as u32, m.other_miners());
        assert!((1..=2).contains(&m.other_miners()));
        let none = parse("[mission]\nminers = 0\nminer_level = 3\n").unwrap();
        assert_eq!((none.other_miners(), none.miner_level), (0, Some(3)));
        assert!(parse("[mission]\nminers = 3\n").is_err());
        assert!(parse("[mission]\nminer_level = 6\n").is_err());
        // The same nest is off a small map, and a small map has 4 sites.
        assert!(parse("[nest.1]\nx = 500\nz = 0\n").is_err());
        assert!(parse("[mission]\nsite = 5\n").is_err());
        assert!(parse("[mission]\nsize = \"huge\"\n").is_err());
        assert!(parse("[mission]\naliens = \"colony\"\n").is_err());
        // Without a race the seed decides, and both come up.
        let races: Vec<Race> = (0..100).map(|s| Mission::seeded(s).race()).collect();
        let hive = races.iter().filter(|r| **r == Race::Hive).count();
        assert!((35..=65).contains(&hive), "{hive} of 100");
    }

    #[test]
    fn mission_world_uses_its_nests_and_stock() {
        let m = parse(
            "[mission]\nseed = 7\n[start]\nore = 777\ncrew = 2\nwalkers = 1\n\
             [nest.1]\nx = 0\nz = -200\n[nest.2]\nx = 150\nz = -150\n[nest.3]\nx = -150\nz = -150\n",
        )
        .unwrap();
        let mut w = crate::world::World::from_mission(&m);
        assert_eq!(w.spawner.nodes.len(), 3);
        assert!(w.spawner.nodes[0].pos.dist(V2::new(0.0, -200.0)) < 12.0);
        assert_eq!(w.bank.ore, 777.0);
        w.land(0);
        let count = |k| (0..w.units.len()).filter(|&i| w.units.kind[i] == k).count();
        assert_eq!(count(UnitKind::Crew), 2);
        assert_eq!(count(UnitKind::Walker), 1);
        assert_eq!(count(UnitKind::Nest), 3);
    }
}
