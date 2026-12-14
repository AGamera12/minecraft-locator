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
