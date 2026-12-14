use super::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const LIMIT: usize = 60;
pub(super) static VERIFIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum CompactnessMode {
    CentroidOffset,
    #[default]
    ProximityPresence,
}

pub(super) fn mode_prior(mode: SearchMode, x: i32, z: i32) -> f32 {
    match mode {
        SearchMode::NormalWorld => (-(f64::from(x).hypot(f64::from(z))) / 2_000_000.).exp() as f32,
        SearchMode::UnstableSmp => 1.,
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) struct Entry {
    pub(super) quality: i32,
    pub(super) x: i32,
    pub(super) z: i32,
}

#[test]
fn verified_candidates_sort_by_descending_rank_score() {
    let candidate = |score, x| Candidate {
        position: Point { x, z: 0 },
        seed: None,
        dimension: None,
        distance_from_center: 0,
        nearby_position: None,
        nearby_distance: None,
        terrain_fit: None,
        rank_score: Some(score),
        signals: None,
        climate_loss: 0.,
        skyline_previews: Vec::new(),
        poses: Vec::new(),
        structure_matches: Vec::new(),
    };
    let mut candidates = vec![candidate(0.61, 1), candidate(0.89, 2)];
    candidates.sort_by(candidate_order);
    assert_eq!(candidates[0].rank_score, Some(0.89));
    assert_eq!(candidates[1].rank_score, Some(0.61));
}

pub(super) struct RunTrace {
    pub target: Point,
    pub tolerance: i32,
    pub proposals: Vec<scene::ProposalTrace>,
    pub entries: Vec<Entry>,
    pub score_components: Vec<ProposalScore>,
}

#[derive(Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) struct ProposalScore {
    pub entry: Entry,
    pub biome_fit: f32,
    pub scene_match: f32,
    pub structure_score: f32,
    pub mode_prior: f32,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Signals {
    pub(super) biome: f32,
    #[serde(default)]
    pub(super) structure_score: f32,
    pub(super) water: Option<f32>,
    pub(super) skyline: f32,
    pub(super) joint: f32,
    #[serde(default)]
    pub(super) relief_confidence: f32,
    #[serde(default)]
    pub(super) waterline_confidence: f32,
    #[serde(default)]
    pub(super) surface_confidence: f32,
    #[serde(default)]
    pub(super) multi_view_confidence: f32,
    pub(super) relief_elevation_score: f32,
    pub(super) waterline_shore_score: f32,
    pub(super) surface_vegetation_score: f32,
    pub(super) multi_clip_consistency_score: f32,
    pub(super) total_score: f32,
    pub(super) source: String,
    pub(super) anchor: Point,
}

fn candidate_order(a: &Candidate, b: &Candidate) -> std::cmp::Ordering {
    b.rank_score
        .unwrap()
        .total_cmp(&a.rank_score.unwrap())
        .then_with(|| b.position.x.cmp(&a.position.x))
        .then_with(|| b.position.z.cmp(&a.position.z))
}

// The least promising entry is always at the root. The same 60 records
// travel with the checkpoint, including when a tile straddles the last ring.
pub(super) fn offer(heap: &mut BinaryHeap<Reverse<Entry>>, entry: Entry) {
    if heap.len() == LIMIT && heap.peek().unwrap().0 >= entry {
        return;
    }
    if heap.iter().any(|e| e.0.x == entry.x && e.0.z == entry.z) {
        return;
    }
    if heap.len() == LIMIT {
        heap.pop();
    }
    heap.push(Reverse(entry));
}

pub(super) fn merge_tile_candidates(
    current: &[Entry],
    candidates: &[Entry],
    quota: Option<usize>,
) -> Vec<Entry> {
    let mut heap = BinaryHeap::with_capacity(LIMIT);
    for &entry in current {
        offer(&mut heap, entry);
    }

    if let Some(quota) = quota {
        let mut selected = candidates.to_vec();
        selected.sort_unstable_by(|a, b| b.cmp(a));
        selected.truncate(quota);
        for entry in selected {
            offer(&mut heap, entry);
        }
    } else {
        for &entry in candidates {
            offer(&mut heap, entry);
        }
    }

    heap.into_sorted_vec()
        .into_iter()
        .map(|entry| entry.0)
        .collect()
}

fn compactness(grid: &[i32], n: i32, x: i32, z: i32, step: i32, r: i32, required: &[i32]) -> f32 {
    let reach = r / step;
    let mut spread = 0.;
    for &biome in required {
        let (mut sx, mut sz, mut count) = (0, 0, 0);
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                if (dx * dx + dz * dz) * step * step <= r * r
                    && grid[((z + dz) * n + x + dx) as usize] == biome
                {
                    sx += dx;
                    sz += dz;
                    count += 1;
                }
            }
        }
        if count == 0 {
            return 0.;
        }
        let scale = step as f32 / count as f32;
        spread += (sx as f32 * scale).powi(2) + (sz as f32 * scale).powi(2);
    }
    (1. - (spread / required.len() as f32).sqrt() / r as f32).clamp(0., 1.)
}

fn proximity_presence(
    grid: &[i32],
    n: i32,
    x: i32,
    z: i32,
    step: i32,
    r: i32,
    required: &[i32],
) -> f32 {
    let reach = r / step;
    let mut total = 0.;
    for &biome in required {
        let mut nearest_distance_sq = None::<i32>;
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let distance_sq = dx * dx + dz * dz;
                if distance_sq * step * step <= r * r
                    && grid[((z + dz) * n + x + dx) as usize] == biome
                {
                    nearest_distance_sq =
                        Some(nearest_distance_sq.map_or(distance_sq, |old| old.min(distance_sq)));
                }
            }
        }
        let Some(nearest_distance_sq) = nearest_distance_sq else {
            return 0.;
        };
        let nearest_distance = (nearest_distance_sq as f32).sqrt() * step as f32;
        total += (1. - nearest_distance / r as f32).clamp(0., 1.);
    }
    total / required.len() as f32
}

pub(super) fn run(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    origin: Point,
) -> Result<SearchResult, String> {
    run_inner(req, seed, version, origin, None)
}

#[cfg(test)]
pub(super) fn run_with_trace(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    origin: Point,
    trace: &mut RunTrace,
) -> Result<SearchResult, String> {
    run_inner(req, seed, version, origin, Some(trace))
}

fn run_inner(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    origin: Point,
    mut trace: Option<&mut RunTrace>,
) -> Result<SearchResult, String> {
    let input = req.global_pool.as_ref().unwrap();
    if input.len() > LIMIT
        || input.iter().any(|e| {
            !(0..=1_000_000).contains(&e.quality)
                || !(-WORLD_LIMIT..WORLD_LIMIT).contains(&e.x)
                || !(-WORLD_LIMIT..WORLD_LIMIT).contains(&e.z)
        })
        || req.primary != -1
        || !req.deep_search
        || req.water_masks.len() > 8
        || req
            .water_masks
            .iter()
            .any(|m| m.len() != 384 || m.iter().any(|v| !(-1..=1).contains(v)))
        || req
            .global_tile_quota
            .is_some_and(|quota| !(1..=LIMIT).contains(&quota))
        || req
            .fallback_skyline_weight
            .is_some_and(|weight| !weight.is_finite() || !(0.0..=1.0).contains(&weight))
        || req
            .pre_rerank_compactness_weight
            .is_some_and(|weight| !weight.is_finite() || !(0.0..=1.0).contains(&weight))
    {
        return Err("Invalid global search inputs.".into());
    }
    let mut result = SearchResult {
        seed: seed.to_string(),
        version: req.version.clone(),
        generation_bundle: resolve_version_bundle(&req.version)?.bundle_label,
        origin,
        size: 1,
        step: 1024,
        cells: vec![0],
        candidates: vec![],
        surface: true,
        primary_samples: 0,
        nearby_samples: 0,
        deep_checked: 0,
        biome_tested: None,
        biome_passed: None,
        tiles_done: None,
        tiles_total: None,
        global_pool: None,
        groups: Vec::new(),
    };
    if req.verify_pool {
        let mut eligible = Vec::with_capacity(input.len());
        for &entry in input {
            let point = Point {
                x: entry.x,
                z: entry.z,
            };
            if !point_in_radius_band(req, point) {
                continue;
            }
            if evaluate_structures(req, seed, version, point)?.is_some() {
                eligible.push(entry);
            }
        }
        result.candidates = verify(req, seed, version, &eligible)?;
        result.deep_checked = input.len();
        return Ok(result);
    }
    let step = (req.radius / 128).max(16);
    let r = req.biome_radius.unwrap_or(192);
    let halo = r.max(192) / step;
    let n = 2 * (req.radius / step + halo) + 1;
    let start = Point {
        x: origin.x - halo * step,
        z: origin.z - halo * step,
    };
    let (grid, h) = parallel::landscape(
        seed,
        version,
        req.dimension,
        start,
        step,
        n,
        req.cache_tiles,
    )?;
    let mut tested = 0;
    let proposals = if let Some(trace) = trace.as_deref_mut() {
        scene::proposals_with_trace(
            &mut tested,
            req,
            &grid,
            &h,
            n,
            start,
            step,
            trace.target,
            trace.tolerance,
            &mut trace.proposals,
        )?
    } else {
        scene::proposals(&mut tested, req, &grid, &h, n, start, step)?
    };
    let mut structure_preferences = std::collections::HashMap::new();
    let mut accepted = Vec::with_capacity(proposals.len());
    for (point, nearby, loss) in proposals {
        if !point_in_radius_band(req, point) {
            continue;
        }
        let Some((preference, matches)) = evaluate_structures(req, seed, version, point)? else {
            continue;
        };
        structure_preferences.insert((point.x, point.z), (preference, matches));
        accepted.push((point, nearby, loss));
    }
    let proposals = accepted;
    let required: Vec<_> = req
        .clues
        .iter()
        .filter(|(_, w)| matches!(w, 3 | 5) && req.biome_radius.is_some())
        .map(|&(id, _)| id)
        .collect();
    result.biome_tested = Some(tested);
    result.biome_passed = Some(proposals.len() as u64);
    let mut scored_entries = Vec::with_capacity(proposals.len());
    for (p, _, loss) in proposals {
        let scene_match = (1. - loss as f32 / 10000.).clamp(0., 1.);
        let biome_fit = if required.len() >= 2 {
            let x = (p.x - start.x) / step;
            let z = (p.z - start.z) / step;
            match req
                .pre_rerank_compactness_mode
                .unwrap_or(CompactnessMode::default())
            {
                CompactnessMode::CentroidOffset => compactness(&grid, n, x, z, step, r, &required),
                CompactnessMode::ProximityPresence => {
                    proximity_presence(&grid, n, x, z, step, r, &required)
                }
            }
        } else {
            0.
        };
        let structure_score = structure_preferences
            .get(&(p.x, p.z))
            .map_or(0.0, |(score, _)| *score);
        let pre_prior_score = if required.len() >= 2 {
            let compactness_weight = req.pre_rerank_compactness_weight.unwrap_or(0.5);
            let biome_scene =
                compactness_weight * biome_fit + (1. - compactness_weight) * scene_match;
            if req
                .structures
                .iter()
                .any(|clue| clue.mode == StructureMode::Preferred)
            {
                0.9 * biome_scene + 0.1 * structure_score
            } else {
                biome_scene
            }
        } else {
            if req
                .structures
                .iter()
                .any(|clue| clue.mode == StructureMode::Preferred)
            {
                0.9 * scene_match + 0.1 * structure_score
            } else {
                scene_match
            }
        };
        let prior = mode_prior(req.search_mode, p.x, p.z);
        let score = 0.95 * pre_prior_score + 0.05 * prior;
        let entry = Entry {
            quality: (score * 1_000_000.).round() as i32,
            x: p.x,
            z: p.z,
        };
        if let Some(trace) = trace.as_deref_mut() {
            trace.entries.push(entry);
            trace.score_components.push(ProposalScore {
                entry,
                biome_fit,
                scene_match,
                structure_score,
                mode_prior: prior,
            });
        }
        scored_entries.push(entry);
    }
    result.global_pool = Some(merge_tile_candidates(
        input,
        &scored_entries,
        req.global_tile_quota,
    ));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heap_is_global_unique_and_bounded() {
        let mut h = BinaryHeap::new();
        for i in (0..1000).rev() {
            let e = Entry {
                x: i,
                z: -i,
                quality: 1000 - i,
            };
            offer(&mut h, e);
            offer(&mut h, e);
            assert!(h.len() <= 60);
        }
        assert_eq!(h.len(), 60);
        assert_eq!(h.peek().unwrap().0.quality, 941);
    }

    #[test]
    fn tile_quota_keeps_best_candidates_before_global_pooling() {
        let current = [Entry {
            quality: 800,
            x: 0,
            z: 0,
        }];
        let candidates = (0..100)
            .map(|index| Entry {
                quality: index,
                x: index + 1,
                z: 0,
            })
            .collect::<Vec<_>>();
        let pool = merge_tile_candidates(&current, &candidates, Some(2));
        assert_eq!(pool.len(), 3);
        assert!(pool.iter().any(|entry| entry.quality == 99));
        assert!(pool.iter().any(|entry| entry.quality == 98));
        assert!(!pool.iter().any(|entry| entry.quality == 97));
    }

    #[test]
    fn proximity_presence_rewards_nearby_required_biomes() {
        let side = 5;
        let mut grid = vec![0; side * side];
        grid[2 * side + 2] = 1;
        grid[2 * side + 3] = 2;
        assert_eq!(
            proximity_presence(&grid, side as i32, 2, 2, 10, 20, &[1, 2]),
            0.75
        );
        assert_eq!(
            proximity_presence(&grid, side as i32, 2, 2, 10, 20, &[1, 3]),
            0.
        );
    }

    #[test]
    fn ranked_pool_is_independent_of_parallel_completion_order() {
        let entries = (0..256)
            .map(|i| Entry {
                quality: (i * 37) % 101,
                x: i * 512 - 65_536,
                z: i * 128 - 32_768,
            })
            .collect::<Vec<_>>();
        let retain = |order: Vec<Entry>| {
            let mut heap = BinaryHeap::new();
            for entry in order {
                offer(&mut heap, entry);
            }
            heap.into_sorted_vec()
        };
        assert_eq!(
            retain(entries.clone()),
            retain(entries.into_iter().rev().collect())
        );
    }

    #[test]
    fn water_observability_ignores_unknown_mask_cells() {
        let mut req: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":-1,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        req.photo_profiles = vec![vec![Some(0.); 24]];
        let mut mask = vec![-1; 384];
        mask[192..].fill(0);
        req.water_masks = vec![mask];
        assert_eq!(skyline_confidence(&req, 0), 1.);
        assert_eq!(water_observability(&req, 0), 0.5);
        req.scene_features = vec![SceneFeatures::default()];
        assert_eq!(observed_water_confidence(&req, 0), 0.);
        req.scene_features.clear();
        assert_eq!(observed_water_confidence(&req, 0), 1.);
    }

    #[test]
    fn fallback_skyline_weight_only_scales_neural_invalid_frames() {
        let mut req: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":-1,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        req.photo_profiles = vec![vec![Some(0.); 24]];
        req.scene_features = vec![SceneFeatures {
            horizon_confidence: 0.8,
            neural_valid: Some(0),
            ..SceneFeatures::default()
        }];
        let baseline = skyline_confidence(&req, 0);
        req.fallback_skyline_weight = Some(0.25);
        assert!((skyline_confidence(&req, 0) - baseline * 0.25).abs() < f32::EPSILON);
        req.scene_features[0].neural_valid = Some(16);
        assert_eq!(skyline_confidence(&req, 0), baseline);
        req.scene_features[0].neural_valid = None;
        assert_eq!(skyline_confidence(&req, 0), baseline);
    }

    #[test]
    fn filtered_photo_profiles_retain_source_indices() {
        let mut req: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":-1,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        req.photo_profiles = vec![vec![None; 24], vec![Some(0.); 24]];
        let engine = pose::Engine::new(&req, 16);
        assert_eq!(engine.source_index(0), 1);
    }

    #[test]
    fn viewpoint_score_is_smooth_and_honors_measured_separation() {
        let pose = |x| pose::Pose {
            x,
            z: 0,
            yaw: 0,
            pitch: 0,
            eye: 1.62,
            error: 0.,
        };
        let close = [pose(0), pose(64)];
        let far = [pose(0), pose(512)];
        assert!(viewpoint_coherence(&close, None) > viewpoint_coherence(&far, None));
        assert_eq!(viewpoint_coherence(&close, Some(64.)), 1.);
        assert!(viewpoint_coherence(&far, Some(64.)) < 0.01);
    }
}

struct Hypothesis {
    pose: pose::Pose,
    curve: Vec<Option<f32>>,
    sky: f32,
    skyline_confidence: f32,
    water: Option<f32>,
    water_confidence: f32,
    cost: f32,
    // Predicted visible peaks, expressed in world coordinates relative to the pin.
    peaks: Vec<(f32, f32)>,
}

pub(super) fn skyline_confidence(req: &SearchRequest, view: usize) -> f32 {
    let profile = &req.photo_profiles[view];
    let coverage = profile.iter().flatten().count() as f32 / profile.len().max(1) as f32;
    let confidence = req
        .scene_features
        .get(view)
        .map_or(coverage, |scene| {
            coverage.min(if scene.horizon_confidence > 0. {
                scene.horizon_confidence.clamp(0., 1.)
            } else {
                1.
            })
        })
        .clamp(0.05, 1.);
    if req
        .scene_features
        .get(view)
        .and_then(|scene| scene.neural_valid)
        == Some(0)
    {
        confidence * req.fallback_skyline_weight.unwrap_or(1.)
    } else {
        confidence
    }
}

fn water_observability(req: &SearchRequest, view: usize) -> f32 {
    let Some(mask) = req.water_masks.get(view) else {
        return 0.;
    };
    let coverage =
        mask.iter().filter(|&&value| value >= 0).count() as f32 / mask.len().max(1) as f32;
    req.scene_features
        .get(view)
        .map_or(coverage, |scene| {
            coverage.min(if scene.water_observability > 0. {
                scene.water_observability.clamp(0., 1.)
            } else {
                1.
            })
        })
        .clamp(0., 1.)
}

fn observed_water_confidence(req: &SearchRequest, view: usize) -> f32 {
    req.scene_features.get(view).map_or(1., |scene| {
        scene
            .water_confidence
            .max(scene.shoreline_confidence)
            .max(scene.water_visible)
            .clamp(0., 1.)
    })
}

pub(super) fn gaussian_similarity(a: f32, b: f32, sigma: f32) -> f32 {
    (-0.5 * ((a - b) / sigma.max(0.001)).powi(2)).exp()
}

pub(super) fn viewpoint_coherence(poses: &[pose::Pose], separation: Option<f32>) -> f32 {
    if poses.len() < 2 {
        return 0.5;
    }

    let mut scores = Vec::new();
    for (i, a) in poses.iter().enumerate() {
        for b in &poses[..i] {
            let gap = (distance_sq(a.point(), b.point()) as f32).sqrt();
            scores.push(
                if let Some(expected) = separation.filter(|_| poses.len() == 2) {
                    gaussian_similarity(gap, expected, 64.)
                } else {
                    (-gap / 512.).exp()
                },
            );
        }
    }
    scores.iter().sum::<f32>() / scores.len().max(1) as f32
}

pub(super) fn combined_score(
    biome: f32,
    relief: f32,
    water: f32,
    vegetation: f32,
    skyline: f32,
    joint: f32,
    consistency: f32,
    relief_confidence: f32,
    water_confidence: f32,
    vegetation_confidence: f32,
    multi_view_confidence: f32,
) -> f32 {
    let weights = [
        0.15,
        0.20 * relief_confidence.clamp(0., 1.),
        0.16 * water_confidence.clamp(0., 1.),
        0.17 * vegetation_confidence.clamp(0., 1.),
        0.12,
        0.10 * multi_view_confidence.clamp(0., 1.),
        0.10 * multi_view_confidence.clamp(0., 1.),
    ];
    let values = [
        biome,
        relief,
        water,
        vegetation,
        skyline,
        joint,
        consistency,
    ];
    weights
        .iter()
        .zip(values)
        .map(|(weight, value)| weight * value.clamp(0., 1.))
        .sum::<f32>()
        / weights.iter().sum::<f32>().max(0.001)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn shape(obs: &[Option<f32>], curve: &[Option<f32>]) -> f32 {
    let mut slopes = 0.;
    let mut n = 0;
    let mut peak = 0.;
    let mut peaks = 0;
    for i in 1..obs.len() {
        if let (Some(a), Some(b), Some(c), Some(d)) = (obs[i - 1], obs[i], curve[i - 1], curve[i]) {
            slopes += ((a - b) - (c - d)).abs().min(0.14);
            n += 1;
            if i + 1 < obs.len() && obs[i + 1].is_some_and(|e| b < a && b < e) {
                peak += (b - d).abs().min(0.14);
                peaks += 1;
            }
        }
    }
    let slope = slopes / n.max(1) as f32;
    0.7 * slope
        + 0.3
            * if peaks > 0 {
                peak / peaks as f32
            } else {
                slope
            }
}

fn project(
    mut wet_at: impl FnMut(f32, f32) -> Option<bool>,
    req: &SearchRequest,
    i: usize,
    p: pose::Pose,
    center: Point,
    h: &[f32],
) -> (Option<f32>, Vec<(f32, f32)>, f32) {
    let ox = (p.x - center.x) as f32;
    let oz = (p.z - center.z) as f32;
    let height = |x: f32, z: f32| {
        h[((z / 4.).round() as i32 + 96) as usize * 193 + ((x / 4.).round() as i32 + 96) as usize]
    };
    let eye = height(ox, oz).max(62.) + p.eye;
    let f = (req.fov.to_radians() / 2.).tan();
    let aspect = req.aspects.get(i).copied().unwrap_or(1.9);
    let (s, c) = (p.pitch as f32).to_radians().sin_cos();
    let (sy, cy) = (p.yaw as f32).to_radians().sin_cos();
    let mask = req.water_masks.get(i).filter(|m| m.iter().any(|&v| v >= 0));
    let mut true_positive = 0;
    let mut false_positive = 0;
    let mut false_negative = 0;
    let mut observed = 0;
    let mut peaks = Vec::new();
    for col in 0..24 {
        let u = ((col as f32 + 0.5) / 12. - 1.) * aspect * f;
        if let Some(mask) = mask {
            for row in 0..16 {
                let v = mask[row * 24 + col];
                if v < 0 {
                    continue;
                }
                observed += 1;
                let down = ((row as f32 + 0.5) / 8. - 1.) * f;
                let forward = c - down * s;
                let dy = down * c + s;
                let mut predicted_water = false;
                if dy > 0. && eye > 62. {
                    let scale = (eye - 62.) / dy;
                    let dx = (-sy * forward - cy * u) * scale;
                    let dz = (cy * forward - sy * u) * scale;
                    let d = dx.hypot(dz);
                    if d > 0.
                        && d <= 192.
                        && wet_at(ox + dx, oz + dz)
                            .unwrap_or_else(|| height(ox + dx, oz + dz) <= 62.)
                    {
                        let steps = (d / 4.).ceil() as i32;
                        predicted_water = (1..steps).all(|k| {
                            let t = k as f32 / steps as f32;
                            height(ox + t * dx, oz + t * dz) < eye + (62. - eye) * t
                        });
                    }
                }
                if predicted_water && v == 1 {
                    true_positive += 1;
                } else if predicted_water {
                    false_positive += 1;
                } else if v == 1 {
                    false_negative += 1;
                }
            }
        }
        let profile = &req.photo_profiles[i];
        if col == 0 || col == 23 {
            continue;
        }
        let (Some(l), Some(v), Some(r)) = (profile[col - 1], profile[col], profile[col + 1]) else {
            continue;
        };
        if v >= l || v >= r || l.max(r) - v < 0.015 {
            continue;
        }
        let forward = c - v.tan() * s;
        let length = u.hypot(forward);
        let dx = (-sy * forward - cy * u) / length;
        let dz = (cy * forward - sy * u) / length;
        let mut best = f32::NEG_INFINITY;
        let mut point = (0., 0.);
        for d in (4..=192).step_by(4) {
            let t = d as f32;
            let x = ox + t * dx;
            let z = oz + t * dz;
            let rise = (height(x, z).max(62.) - eye) / t;
            if rise > best {
                best = rise;
                point = (x, z);
            }
        }
        if (best.atan() - (-(v.tan() * c + s)).atan2(length)).abs() < 0.08 {
            peaks.push(point);
        }
    }
    let water = (observed >= 3).then(|| {
        let denominator = 2 * true_positive + false_positive + false_negative;
        if denominator == 0 {
            1.
        } else {
            2. * true_positive as f32 / denominator as f32
        }
    });
    (water, peaks, water_observability(req, i))
}

pub(super) fn waterline_match(
    req: &SearchRequest,
    center: Point,
    poses: &[pose::Pose],
    raw: &[f32],
    engine: &pose::Engine,
) -> Option<(f32, f32)> {
    let mut score_sum = 0.;
    let mut confidence_sum = 0.;
    for (view, &camera) in poses.iter().enumerate() {
        let source_view = engine.source_index(view);
        let observed_water = observed_water_confidence(req, source_view);
        if observed_water <= 0. {
            continue;
        }
        let (score, _, confidence) = project(|_, _| None, req, source_view, camera, center, raw);
        if let Some(score) = score {
            let weight = confidence * observed_water;
            score_sum += score * weight;
            confidence_sum += weight;
        }
    }
    (confidence_sum > 0.05).then_some((
        score_sum / confidence_sum,
        confidence_sum / poses.len().max(1) as f32,
    ))
}

fn pair(a: &Hypothesis, b: &Hypothesis, req: &SearchRequest) -> f32 {
    let gap = (distance_sq(a.pose.point(), b.pose.point()) as f32).sqrt();
    if let Some(expected) = req.separation.filter(|_| req.photo_profiles.len() == 2) {
        return ((gap - expected).abs() / 64.).min(1.);
    }
    // Only compare landmarks in overlapping frusta. Distinct views can
    // legitimately contain no shared peaks.
    let yaw = ((a.pose.yaw - b.pose.yaw + 180).rem_euclid(360) - 180).abs();
    let spatial = (gap / 512.).clamp(0., 1.);
    if yaw > 65 || a.peaks.is_empty() || b.peaks.is_empty() {
        return 0.1 * spatial;
    }
    let closest = a
        .peaks
        .iter()
        .flat_map(|&(x, z)| b.peaks.iter().map(move |&(u, v)| (x - u).hypot(z - v)))
        .fold(f32::INFINITY, f32::min);
    0.15 * spatial + 0.85 * ((closest - 12.) / 64.).clamp(0., 1.)
}

// Bounded joint assignment over multiple plausible cameras per view.
fn choose(
    rows: &[Vec<Hypothesis>],
    req: &SearchRequest,
    engine: &pose::Engine,
) -> (Vec<usize>, f32) {
    let mut beam = vec![(0f32, 0f32, Vec::<usize>::new())];
    let n = rows.len();
    let view_weights: Vec<_> = (0..n)
        .map(|i| {
            let source = engine.source_index(i);
            skyline_confidence(req, source)
                .max(water_observability(req, source) * observed_water_confidence(req, source))
        })
        .collect();
    let total_view_weight = view_weights.iter().sum::<f32>().max(0.001);
    let mut total_pair_weight = 0.;
    for i in 0..n {
        for j in i + 1..n {
            total_pair_weight += view_weights[i].min(view_weights[j]);
        }
    }
    total_pair_weight = total_pair_weight.max(0.001);
    for (view, row) in rows.iter().enumerate() {
        let mut next = Vec::new();
        for (cost, penalty, ids) in beam {
            for (j, h) in row.iter().enumerate() {
                let extra = ids
                    .iter()
                    .enumerate()
                    .map(|(i, &id)| {
                        pair(&rows[i][id], h, req) * view_weights[i].min(view_weights[view])
                            / total_pair_weight
                    })
                    .sum::<f32>();
                let mut path = ids.clone();
                path.push(j);
                next.push((
                    cost + h.cost * view_weights[view] / total_view_weight + 0.15 * extra,
                    penalty + extra,
                    path,
                ));
            }
        }
        next.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
        next.truncate(64);
        beam = next;
    }
    let (_, penalty, ids) = beam.remove(0);
    (ids, penalty)
}

fn fit(
    java: Option<&mut vanilla::Vanilla>,
    req: &SearchRequest,
    entry: Entry,
    raw: &[f32],
    engine: &pose::Engine,
    seed: i64,
    version: i32,
) -> Result<Candidate, String> {
    check_cancel()?;
    let center = Point {
        x: entry.x,
        z: entry.z,
    };
    let surface: Vec<_> = raw.iter().map(|&v| v.max(62.)).collect();
    let samples = engine.hypotheses(&surface, center, req);
    let key = |x: f32, z: f32| (center.x + x.floor() as i32, center.z + z.floor() as i32);
    let mut exact = std::collections::HashMap::new();
    if let Some(worker) = java {
        let mut points = std::collections::BTreeSet::new();
        for (i, poses) in samples.iter().enumerate() {
            let source_view = engine.source_index(i);
            for &p in poses {
                project(
                    |x, z| {
                        points.insert(key(x, z));
                        Some(false)
                    },
                    req,
                    source_view,
                    p,
                    center,
                    raw,
                );
            }
        }
        let points: Vec<_> = points.into_iter().collect();
        let mask = worker.shore(&points)?;
        exact.extend(points.into_iter().zip(mask));
    }
    let mut rows = Vec::new();
    for (i, poses) in samples.into_iter().enumerate() {
        let source_view = engine.source_index(i);
        let mut row = Vec::new();
        for p in poses {
            let curve = engine.curve(&surface, center, i, p);
            let error = 0.7 * p.error + 0.3 * shape(&req.photo_profiles[source_view], &curve);
            let sky = 1. / (1. + (error.to_degrees() / 3.).powi(2));
            let (water, peaks, water_confidence) = project(
                |x, z| exact.get(&key(x, z)).copied(),
                req,
                source_view,
                p,
                center,
                raw,
            );
            let skyline_confidence = skyline_confidence(req, source_view);
            let skyline_weight = 0.65 * skyline_confidence;
            let water_weight = if water.is_some() {
                0.35 * water_confidence * observed_water_confidence(req, source_view)
            } else {
                0.
            };
            let cost = (skyline_weight * (1. - sky) + water_weight * water.map_or(0., |w| 1. - w))
                / (skyline_weight + water_weight).max(0.001);
            row.push(Hypothesis {
                pose: p,
                curve,
                sky,
                skyline_confidence,
                water,
                water_confidence,
                cost,
                peaks,
            });
        }
        row.sort_by(|a, b| {
            a.cost
                .total_cmp(&b.cost)
                .then_with(|| a.pose.x.cmp(&b.pose.x))
                .then_with(|| a.pose.z.cmp(&b.pose.z))
                .then_with(|| a.pose.yaw.cmp(&b.pose.yaw))
                .then_with(|| a.pose.pitch.cmp(&b.pose.pitch))
        });
        row.truncate(12);
        if row.is_empty() {
            return Err("No camera inside the selected quadrants.".into());
        }
        rows.push(row);
    }
    let (ids, penalty) = choose(&rows, req, engine);
    let selected: Vec<_> = ids.iter().enumerate().map(|(i, &j)| &rows[i][j]).collect();
    let poses: Vec<_> = selected.iter().map(|s| s.pose).collect();
    let previews = selected.iter().map(|s| s.curve.clone()).collect();
    let (sky_sum, sky_weight, water_sum, water_weight) =
        selected
            .iter()
            .fold((0., 0., 0., 0.), |(ss, sw, ws, ww), s| {
                let water_weight = if s.water.is_some() {
                    s.water_confidence
                } else {
                    0.
                };
                (
                    ss + s.sky * s.skyline_confidence,
                    sw + s.skyline_confidence,
                    ws + s.water.unwrap_or_default() * water_weight,
                    ww + water_weight,
                )
            });
    let water = (water_weight > 0.05).then_some(water_sum / water_weight.max(0.001));
    let skyline_fit = sky_sum / sky_weight.max(0.001);
    let (framing_sum, framing_weight) =
        selected
            .iter()
            .enumerate()
            .fold((0., 0.), |(sum, weight), (view, hypothesis)| {
                let source_view = engine.source_index(view);
                let Some(scene) = req.scene_features.get(source_view) else {
                    return (sum, weight);
                };
                let confidence = scene.horizon_confidence.clamp(0., 1.);
                (
                    sum + gaussian_similarity(
                        (hypothesis.pose.pitch as f32).to_radians(),
                        scene.theta_img,
                        12f32.to_radians(),
                    ) * confidence,
                    weight + confidence,
                )
            });
    let sky = if framing_weight > 0. {
        0.85 * skyline_fit + 0.15 * framing_sum / framing_weight
    } else {
        skyline_fit
    };
    let start = Point {
        x: center.x - 384,
        z: center.z - 384,
    };
    let grid = sample_biomes(seed, version, req.dimension, start, 32, 25)?;
    let detail = scene::detail_costs(req, &poses, &grid, 25, start, 32);
    let vegetation_mismatch = ((detail.vegetation + detail.surface) / 0.024).clamp(0., 1.);
    let biome = entry.quality as f32 / 1_000_000.;
    let biome = if let Some(clue) = req.photo_coast {
        let coast = sample_biomes(
            seed,
            version,
            req.dimension,
            Point {
                x: center.x - 128,
                z: center.z - 128,
            },
            16,
            17,
        )?;
        biome * (1. - coast_error(&coast, clue).clamp(0., 1.))
    } else {
        biome
    };
    let has_multiple_views = poses.len() > 1;
    let joint = if has_multiple_views {
        viewpoint_coherence(&poses, req.separation)
    } else {
        0.5
    };
    let multi_clip_consistency_score = if has_multiple_views {
        (1. - penalty).clamp(0., 1.)
    } else {
        0.5
    };
    let mut observed_relief = 0f32;
    let mut relief_weight = 0f32;
    let mut shoreline_weight = 0f32;
    let mut surface_weight = 0f32;
    let mut feature_frames = 0f32;
    for view in 0..selected.len() {
        let Some(scene) = req.scene_features.get(engine.source_index(view)) else {
            continue;
        };
        feature_frames += 1.;
        let natural_confidence =
            (1. - 0.75 * scene.build_mask_confidence.clamp(0., 1.)).clamp(0.25, 1.);
        let confidence = scene.relief_confidence.clamp(0., 1.) * natural_confidence;
        let cue = scene.elevation_contrast * 0.40
            + scene.relief_undulating * 0.25
            + scene.relief_steep * 0.20
            + scene.cliff_ridge * 0.15;
        observed_relief += cue * confidence;
        relief_weight += confidence;
        shoreline_weight += (scene.water_observability
            * scene.shoreline_confidence.max(scene.water_confidence))
        .clamp(0., 1.);
        surface_weight += scene.surface_confidence.clamp(0., 1.) * natural_confidence;
    }
    if req.scene_features.is_empty() && !req.photo_relief.is_empty() {
        observed_relief = req.photo_relief.iter().sum::<f32>() / req.photo_relief.len() as f32;
        relief_weight = req.photo_relief.len() as f32;
    }
    if relief_weight > 0. {
        observed_relief /= relief_weight;
    }
    let mut sorted_heights = raw.to_vec();
    sorted_heights.sort_by(f32::total_cmp);
    let low = sorted_heights[sorted_heights.len() / 10];
    let high = sorted_heights[sorted_heights.len() * 9 / 10];
    let candidate_relief = ((high - low) / 96.).clamp(0., 1.);
    let relief_elevation_score = if relief_weight > 0. {
        gaussian_similarity(candidate_relief, observed_relief, 0.24)
    } else {
        0.5
    };
    let waterline_shore_score = water.unwrap_or(0.5);
    let surface_vegetation_score = if surface_weight > 0. {
        (1. - vegetation_mismatch).clamp(0., 1.)
    } else {
        0.5
    };
    let frame_count = feature_frames.max(1.);
    let relief_reliability = (relief_weight / frame_count).clamp(0., 1.);
    let shoreline_reliability = if feature_frames == 0. {
        (water_weight / selected.len().max(1) as f32).clamp(0., 1.)
    } else {
        (shoreline_weight / frame_count).clamp(0., 1.)
    };
    let surface_reliability = if feature_frames == 0. && !req.features.is_empty() {
        1.
    } else {
        (surface_weight / frame_count).clamp(0., 1.)
    };
    let visual_score = combined_score(
        biome,
        relief_elevation_score,
        waterline_shore_score,
        surface_vegetation_score,
        sky,
        joint,
        multi_clip_consistency_score,
        relief_reliability,
        shoreline_reliability,
        surface_reliability,
        if has_multiple_views { 1. } else { 0. },
    );
    let (structure_score, structure_matches) = evaluate_structures(req, seed, version, center)?
        .ok_or_else(|| "A global finalist no longer satisfies its structure clues.".to_string())?;
    let total_score = if req
        .structures
        .iter()
        .any(|clue| clue.mode == StructureMode::Preferred)
    {
        0.9 * visual_score + 0.1 * structure_score
    } else {
        visual_score
    };
    let source = if req.vanilla {
        "Java base noise"
    } else {
        "Estimated heights"
    };
    VERIFIED.fetch_add(1, Ordering::Relaxed);
    Ok(Candidate {
        position: center,
        seed: None,
        dimension: None,
        distance_from_center: (center.x as f64).hypot(center.z as f64).round() as u32,
        nearby_position: None,
        nearby_distance: None,
        structure_matches,
        terrain_fit: Some(format!("{source} · {:.1}/100 fit", 100. * total_score)),
        rank_score: Some(total_score),
        climate_loss: 0.,
        signals: Some(Signals {
            biome,
            structure_score,
            water,
            skyline: sky,
            joint,
            relief_confidence: relief_reliability,
            waterline_confidence: shoreline_reliability,
            surface_confidence: surface_reliability,
            multi_view_confidence: if has_multiple_views { 1. } else { 0. },
            relief_elevation_score,
            waterline_shore_score,
            surface_vegetation_score,
            multi_clip_consistency_score,
            total_score,
            source: source.into(),
            anchor: center,
        }),
        poses,
        skyline_previews: previews,
    })
}

fn verify(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    pool: &[Entry],
) -> Result<Vec<Candidate>, String> {
    if req.photo_profiles.is_empty()
        || req
            .photo_profiles
            .iter()
            .any(|r| r.iter().flatten().count() < 16)
    {
        return Err(
            "Global verification needs at least 16 readable skyline columns in each view.".into(),
        );
    }
    if pool
        .iter()
        .any(|e| quadrant(Point { x: e.x, z: e.z }) & req.quadrants == 0)
    {
        return Err("Finalist outside selected quadrants.".into());
    }
    let mut out = Vec::new();
    if pool.is_empty() {
        return Ok(out);
    }
    if req.vanilla {
        let mut worker = vanilla::Vanilla::launch(seed)?;
        let engine = pose::Engine::new(req, 4);
        for &e in pool {
            check_cancel()?;
            let h = worker.sample(Point {
                x: e.x.div_euclid(4) * 4,
                z: e.z.div_euclid(4) * 4,
            })?;
            out.push(fit(Some(&mut worker), req, e, &h, &engine, seed, version)?);
        }
    } else {
        let workers = std::thread::available_parallelism()
            .map_or(1, |n| n.get().saturating_sub(1).clamp(1, 8));
        std::thread::scope(|scope| -> Result<(), String> {
            let mut jobs = vec![];
            for chunk in pool.chunks(pool.len().div_ceil(workers)) {
                jobs.push(scope.spawn(move || {
                    let engine = pose::Engine::new(req, 4);
                    let mut h = vec![0.; 193 * 193];
                    let mut results = vec![];
                    for &e in chunk {
                        check_cancel()?;
                        if unsafe {
                            locator_sample_relief(
                                seed as u64,
                                version,
                                req.dimension.cubiomes(),
                                e.x,
                                e.z,
                                193,
                                4,
                                h.as_mut_ptr(),
                            )
                        } != 0
                        {
                            return Err("Terrain unavailable".to_string());
                        }
                        results.push(fit(None, req, e, &h, &engine, seed, version)?);
                    }
                    Ok(results)
                }));
            }
            for job in jobs {
                out.extend(job.join().map_err(|_| "Verification worker failed")??);
            }
            Ok(())
        })?;
    }
    out.sort_by(candidate_order);
    let mut deduplicated = Vec::with_capacity(req.top_k);
    for candidate in out {
        if deduplicated
            .iter()
            .any(|kept: &Candidate| distance_sq(kept.position, candidate.position) <= 256 * 256)
        {
            continue;
        }
        deduplicated.push(candidate);
        if deduplicated.len() == req.top_k {
            break;
        }
    }
    Ok(deduplicated)
}
