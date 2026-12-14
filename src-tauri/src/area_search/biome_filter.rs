use super::Dimension;

pub(super) struct BiomeDefinition {
    pub id: i32,
    pub key: &'static str,
    pub label: &'static str,
    pub dimension: Dimension,
    pub category: &'static str,
    pub min_version_bundle: Option<&'static str>,
}

macro_rules! biome {
    ($id:literal, $key:literal, $label:literal, $dimension:ident, $category:literal) => {
        BiomeDefinition {
            id: $id,
            key: $key,
            label: $label,
            dimension: Dimension::$dimension,
            category: $category,
            min_version_bundle: None,
        }
    };
}

macro_rules! pale_garden {
    () => {
        BiomeDefinition {
            id: 186,
            key: "pale_garden",
            label: "Pale Garden",
            dimension: Dimension::Overworld,
            category: "Forests",
            min_version_bundle: Some("bundle_1_21_4_to_1_21_11"),
        }
    };
}

pub(super) const BIOMES: &[BiomeDefinition] = &[
    biome!(0, "ocean", "Ocean", Overworld, "Oceans"),
    biome!(1, "plains", "Plains", Overworld, "Plains / Savanna"),
    biome!(2, "desert", "Desert", Overworld, "Arid"),
    biome!(
        3,
        "windswept_hills",
        "Windswept hills",
        Overworld,
        "Mountains"
    ),
    biome!(4, "forest", "Forest", Overworld, "Forests"),
    biome!(5, "taiga", "Taiga", Overworld, "Forests"),
    biome!(6, "swamp", "Swamp", Overworld, "Swamps / Rivers"),
    biome!(7, "river", "River", Overworld, "Swamps / Rivers"),
    biome!(8, "nether_wastes", "Nether wastes", Nether, "Nether"),
    biome!(9, "the_end", "The End", End, "End"),
    biome!(10, "frozen_ocean", "Frozen ocean", Overworld, "Oceans"),
    biome!(
        11,
        "frozen_river",
        "Frozen river",
        Overworld,
        "Swamps / Rivers"
    ),
    biome!(
        12,
        "snowy_plains",
        "Snowy plains",
        Overworld,
        "Plains / Savanna"
    ),
    biome!(
        14,
        "mushroom_fields",
        "Mushroom fields",
        Overworld,
        "Forests"
    ),
    biome!(16, "beach", "Beach", Overworld, "Oceans"),
    biome!(21, "jungle", "Jungle", Overworld, "Forests"),
    biome!(23, "sparse_jungle", "Sparse jungle", Overworld, "Forests"),
    biome!(24, "deep_ocean", "Deep ocean", Overworld, "Oceans"),
    biome!(25, "stony_shore", "Stony shore", Overworld, "Oceans"),
    biome!(26, "snowy_beach", "Snowy beach", Overworld, "Oceans"),
    biome!(27, "birch_forest", "Birch forest", Overworld, "Forests"),
    biome!(29, "dark_forest", "Dark forest", Overworld, "Forests"),
    biome!(30, "snowy_taiga", "Snowy taiga", Overworld, "Forests"),
    biome!(
        32,
        "old_growth_pine_taiga",
        "Old growth pine taiga",
        Overworld,
        "Forests"
    ),
    biome!(
        34,
        "windswept_forest",
        "Windswept forest",
        Overworld,
        "Mountains"
    ),
    biome!(35, "savanna", "Savanna", Overworld, "Plains / Savanna"),
    biome!(
        36,
        "savanna_plateau",
        "Savanna plateau",
        Overworld,
        "Plains / Savanna"
    ),
    biome!(37, "badlands", "Badlands", Overworld, "Arid"),
    biome!(38, "wooded_badlands", "Wooded badlands", Overworld, "Arid"),
    biome!(40, "small_end_islands", "Small End islands", End, "End"),
    biome!(41, "end_midlands", "End midlands", End, "End"),
    biome!(42, "end_highlands", "End highlands", End, "End"),
    biome!(43, "end_barrens", "End barrens", End, "End"),
    biome!(44, "warm_ocean", "Warm ocean", Overworld, "Oceans"),
    biome!(45, "lukewarm_ocean", "Lukewarm ocean", Overworld, "Oceans"),
    biome!(46, "cold_ocean", "Cold ocean", Overworld, "Oceans"),
    biome!(
        47,
        "deep_warm_ocean",
        "Deep warm ocean",
        Overworld,
        "Oceans"
    ),
    biome!(
        48,
        "deep_lukewarm_ocean",
        "Deep lukewarm ocean",
        Overworld,
        "Oceans"
    ),
    biome!(
        49,
        "deep_cold_ocean",
        "Deep cold ocean",
        Overworld,
        "Oceans"
    ),
    biome!(
        50,
        "deep_frozen_ocean",
        "Deep frozen ocean",
        Overworld,
        "Oceans"
    ),
    biome!(
        129,
        "sunflower_plains",
        "Sunflower plains",
        Overworld,
        "Plains / Savanna"
    ),
    biome!(
        131,
        "windswept_gravelly_hills",
        "Windswept gravelly hills",
        Overworld,
        "Mountains"
    ),
    biome!(132, "flower_forest", "Flower forest", Overworld, "Forests"),
    biome!(140, "ice_spikes", "Ice spikes", Overworld, "Mountains"),
    biome!(
        155,
        "old_growth_birch_forest",
        "Old growth birch forest",
        Overworld,
        "Forests"
    ),
    biome!(
        160,
        "old_growth_spruce_taiga",
        "Old growth spruce taiga",
        Overworld,
        "Forests"
    ),
    biome!(
        163,
        "windswept_savanna",
        "Windswept savanna",
        Overworld,
        "Plains / Savanna"
    ),
    biome!(165, "eroded_badlands", "Eroded badlands", Overworld, "Arid"),
    biome!(168, "bamboo_jungle", "Bamboo jungle", Overworld, "Forests"),
    biome!(
        170,
        "soul_sand_valley",
        "Soul Sand Valley",
        Nether,
        "Nether"
    ),
    biome!(171, "crimson_forest", "Crimson forest", Nether, "Nether"),
    biome!(172, "warped_forest", "Warped forest", Nether, "Nether"),
    biome!(173, "basalt_deltas", "Basalt deltas", Nether, "Nether"),
    biome!(
        174,
        "dripstone_caves",
        "Dripstone caves",
        Overworld,
        "Caves"
    ),
    biome!(175, "lush_caves", "Lush caves", Overworld, "Caves"),
    biome!(177, "meadow", "Meadow", Overworld, "Plains / Savanna"),
    biome!(178, "grove", "Grove", Overworld, "Forests"),
    biome!(179, "snowy_slopes", "Snowy slopes", Overworld, "Mountains"),
    biome!(180, "jagged_peaks", "Jagged peaks", Overworld, "Mountains"),
    biome!(181, "frozen_peaks", "Frozen peaks", Overworld, "Mountains"),
    biome!(182, "stony_peaks", "Stony peaks", Overworld, "Mountains"),
    biome!(183, "deep_dark", "Deep dark", Overworld, "Caves"),
    biome!(
        184,
        "mangrove_swamp",
        "Mangrove swamp",
        Overworld,
        "Swamps / Rivers"
    ),
    biome!(185, "cherry_grove", "Cherry grove", Overworld, "Forests"),
    pale_garden!(),
];

pub(super) fn climate_tags(category: &str) -> &'static [&'static str] {
    match category {
        "Oceans" => &["wet", "coastal"],
        "Plains / Savanna" => &["open", "temperate"],
        "Arid" => &["dry", "warm"],
        "Mountains" => &["elevated", "cool"],
        "Forests" => &["wooded", "temperate"],
        "Swamps / Rivers" => &["wet", "lowland"],
        "Caves" => &["underground"],
        "Nether" => &["nether"],
        "End" => &["end"],
        _ => &[],
    }
}

// One bit per confirmed clue. All required biomes must occur in the same
// circular neighborhood. The sampler includes a halo beyond tile boundaries.
pub(super) struct Filter {
    bits: [u64; 256],
    required: u64,
    excluded: u64,
    required_ids: Vec<(usize, i32)>,
    excluded_ids: Vec<(usize, i32)>,
    offsets: Vec<isize>,
}

impl Filter {
    pub fn new(clues: &[(i32, i32)], radius: i32, step: i32, side: i32) -> Self {
        let mut filter = Self {
            bits: [0; 256],
            required: 0,
            excluded: 0,
            required_ids: Vec::new(),
            excluded_ids: Vec::new(),
            offsets: Vec::new(),
        };
        for (i, &(id, weight)) in clues.iter().enumerate() {
            let bit = 1u64 << i;
            match weight {
                3 | 5 => {
                    filter.required |= bit;
                    filter.required_ids.push((i, id));
                }
                -5 => {
                    filter.excluded |= bit;
                    filter.excluded_ids.push((i, id));
                }
                _ => continue,
            }
            filter.bits[id as usize] |= bit;
        }
        let reach = radius / step;
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                if (dx * dx + dz * dz) * step * step <= radius * radius {
                    filter.offsets.push((dz * side + dx) as isize);
                }
            }
        }
        filter
    }

    pub fn accepts(&self, grid: &[i32], center: usize) -> bool {
        let mut found = 0;
        for &offset in &self.offsets {
            let id = grid[(center as isize + offset) as usize];
            found |= self.bits[id as usize];
            if found & self.excluded != 0 {
                return false;
            }
            if self.excluded == 0 && found & self.required == self.required {
                return true;
            }
        }
        found & self.required == self.required
    }

    pub fn rejection_reason(&self, grid: &[i32], center: usize) -> Option<String> {
        let mut found = 0;
        for &offset in &self.offsets {
            let id = grid[(center as isize + offset) as usize];
            found |= self.bits[id as usize];
        }
        let excluded = self
            .excluded_ids
            .iter()
            .filter_map(|&(index, id)| (found & (1u64 << index) != 0).then_some(id))
            .collect::<Vec<_>>();
        let missing = self
            .required_ids
            .iter()
            .filter_map(|&(index, id)| (found & (1u64 << index) == 0).then_some(id))
            .collect::<Vec<_>>();
        if excluded.is_empty() && missing.is_empty() {
            return None;
        }
        let mut reasons = Vec::new();
        if !missing.is_empty() {
            reasons.push(format!(
                "missing required biome IDs {missing:?} within the configured radius"
            ));
        }
        if !excluded.is_empty() {
            reasons.push(format!(
                "found excluded biome IDs {excluded:?} within the configured radius"
            ));
        }
        Some(reasons.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_required_no_forbidden_and_soft_clues_ignored() {
        let mut grid = vec![1; 49];
        let f = Filter::new(&[(6, 3), (5, 5), (2, -5), (1, -2), (7, 2)], 192, 64, 7);
        grid[21] = 6;
        assert!(!f.accepts(&grid, 24));
        grid[27] = 5;
        grid[0] = 2; // Outside circle
        assert!(f.accepts(&grid, 24));
        grid[45] = 2; // On the boundary
        assert!(!f.accepts(&grid, 24));
    }
    #[test]
    fn exclusion_only_and_unknown() {
        let f = Filter::new(&[(0, -5)], 128, 64, 5);
        let mut grid = vec![255; 25];
        assert!(f.accepts(&grid, 12));
        grid[12] = 0;
        assert!(!f.accepts(&grid, 12));
    }

    #[test]
    fn radius_200_keeps_a_196_block_required_biome() {
        let side = 101;
        let center = 50 * side + 50;
        let mut grid = vec![0; side * side];
        grid[50 * side + 99] = 6;
        let exact_200 = Filter::new(&[(6, 5)], 200, 4, side as i32);
        let rounded_192 = Filter::new(&[(6, 5)], 192, 4, side as i32);
        assert!(exact_200.accepts(&grid, center));
        assert!(!rounded_192.accepts(&grid, center));
        assert_eq!(
            rounded_192.rejection_reason(&grid, center),
            Some("missing required biome IDs [6] within the configured radius".into())
        );
    }
}
