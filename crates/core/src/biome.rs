//! Biomes: the kind of land a map is. Each one shapes the ground (see
//! `terrain::relief`), sets how much rock there is, and has a default crater
//! intensity. The front end colors the ground by biome.

use crate::math::mix64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Biome {
    /// Grey regolith, gentle relief, craters.
    #[default]
    Cratered = 0,
    /// Hills and valleys, soil and grass.
    TemperateForest = 1,
    /// Steeper hills, dark wet soil.
    Rainforest = 2,
    /// Long parallel dunes and rock mesas.
    Desert = 3,
    /// Low rolling ground, frost.
    Tundra = 4,
    /// Smooth ice sheets cut by crevasses.
    Glacier = 5,
}

pub const BIOMES: [Biome; 6] = [
    Biome::Cratered,
    Biome::TemperateForest,
    Biome::Rainforest,
    Biome::Desert,
    Biome::Tundra,
    Biome::Glacier,
];

impl Biome {
    /// Name used in mission files (`biome = "desert"`).
    pub fn key(self) -> &'static str {
        match self {
            Biome::Cratered => "cratered",
            Biome::TemperateForest => "temperate_forest",
            Biome::Rainforest => "rainforest",
            Biome::Desert => "desert",
            Biome::Tundra => "tundra",
            Biome::Glacier => "glacier",
        }
    }

    /// Name shown to the player.
    pub fn name(self) -> &'static str {
        match self {
            Biome::Cratered => "Cratered plain",
            Biome::TemperateForest => "Temperate forest",
            Biome::Rainforest => "Rainforest",
            Biome::Desert => "Desert",
            Biome::Tundra => "Tundra",
            Biome::Glacier => "Glacier",
        }
    }

    pub fn from_key(s: &str) -> Option<Biome> {
        BIOMES.iter().copied().find(|b| b.key() == s)
    }

    /// The biome a seed gets when the mission names none.
    pub fn from_seed(seed: u64) -> Biome {
        BIOMES[(mix64(seed ^ 0xb10e) % BIOMES.len() as u64) as usize]
    }

    /// Crater intensity when the mission names none.
    pub fn default_craters(self) -> Craters {
        match self {
            Biome::Cratered => Craters::Medium,
            Biome::Desert | Biome::Tundra => Craters::Light,
            _ => Craters::None,
        }
    }

    /// Share of the ground under water when the mission names none: lakes
    /// in the forests and tundra, frozen lakes on the glacier.
    pub fn default_water(self) -> f32 {
        match self {
            Biome::TemperateForest => 0.12,
            Biome::Rainforest => 0.18,
            Biome::Tundra | Biome::Glacier => 0.1,
            Biome::Cratered | Biome::Desert => 0.0,
        }
    }

    /// Share of the open, gentle ground (away from sites, deposits and
    /// water) that is forest.
    pub fn forest(self) -> f32 {
        match self {
            Biome::Rainforest => 0.55,
            Biome::TemperateForest => 0.32,
            Biome::Tundra => 0.08,
            _ => 0.0,
        }
    }

    /// Rock-field threshold on the rock noise (0 to 1): lower means more rock.
    pub fn rock_threshold(self) -> f32 {
        match self {
            Biome::Cratered => 0.7,
            Biome::TemperateForest | Biome::Rainforest => 0.72,
            Biome::Desert => 0.66,
            Biome::Tundra => 0.72,
            Biome::Glacier => 0.8,
        }
    }
}

/// How many craters a map has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Craters {
    #[default]
    None = 0,
    Light = 1,
    Medium = 2,
    Heavy = 3,
}

pub const CRATERS: [Craters; 4] = [
    Craters::None,
    Craters::Light,
    Craters::Medium,
    Craters::Heavy,
];

impl Craters {
    pub fn key(self) -> &'static str {
        match self {
            Craters::None => "none",
            Craters::Light => "light",
            Craters::Medium => "medium",
            Craters::Heavy => "heavy",
        }
    }

    pub fn from_key(s: &str) -> Option<Craters> {
        CRATERS.iter().copied().find(|c| c.key() == s)
    }

    /// Craters per square kilometer.
    pub fn density(self) -> f32 {
        match self {
            Craters::None => 0.0,
            Craters::Light => 45.0,
            Craters::Medium => 130.0,
            Craters::Heavy => 340.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_seeds_pick_every_biome() {
        for b in BIOMES {
            assert_eq!(Biome::from_key(b.key()), Some(b));
        }
        for c in CRATERS {
            assert_eq!(Craters::from_key(c.key()), Some(c));
        }
        let mut seen = [false; 6];
        for seed in 0..200 {
            seen[Biome::from_seed(seed) as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }
}
