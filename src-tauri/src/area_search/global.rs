use super::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const LIMIT: usize = 60;
pub(super) static VERIFIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Signals {
    pub(super) biome: f32,
    pub(super) water: Option<f32>,
    pub(super) skyline: f32,
    pub(super) joint: f32,
    pub(super) relief_elevation_score: f32,
    pub(super) waterline_shore_score: f32,
    pub(super) surface_vegetation_score: f32,
    pub(super) multi_clip_consistency_score: f32,
    pub(super) total_score: f32,
    pub(super) source: String,
    pub(super) anchor: Point,
}

// The least promising entry is always at the root. The same 60 records
// travel with the checkpoint, including when a tile straddles the last ring.
fn offer(heap: &mut BinaryHeap<Reverse<Entry>>, entry: Entry) {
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

pub(super) fn run(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    origin: Point,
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
    {
        return Err("Invalid global search inputs.".into());
    }
    let mut result = SearchResult {
        seed: seed.to_string(),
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
    };
    if req.verify_pool {
        result.candidates = verify(req, seed, version, input)?;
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
    let (grid, h) = parallel::landscape(seed, version, start, step, n)?;
    let mut tested = 0;
    let proposals = scene::proposals(&mut tested, req, &grid, &h, n, start, step)?;
    let required: Vec<_> = req
        .clues
        .iter()
        .filter(|(_, w)| matches!(w, 3 | 5) && req.biome_radius.is_some())
        .map(|&(id, _)| id)
        .collect();
    result.biome_tested = Some(tested);
    result.biome_passed = Some(proposals.len() as u64);
    let mut heap = BinaryHeap::with_capacity(LIMIT);
    for &e in input {
        offer(&mut heap, e);
    }
    for (p, _, loss) in proposals {
        let scene = (1. - loss as f32 / 10000.).clamp(0., 1.);
        let score = if required.len() >= 2 {
            let tight = compactness(
                &grid,
                n,
                (p.x - start.x) / step,
                (p.z - start.z) / step,
                step,
                r,
                &required,
            );
            0.8 * tight + 0.2 * scene
        } else {
            scene
        };
        let score = 0.95 * score + 0.05 * mode_prior(req.search_mode, p.x, p.z);
        offer(
            &mut heap,
            Entry {
                quality: (score * 1_000_000.).round() as i32,
                x: p.x,
                z: p.z,
            },
        );
    }
    result.global_pool = Some(heap.into_sorted_vec().into_iter().map(|e| e.0).collect());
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
}

struct Hypothesis {
    pose: pose::Pose,
    curve: Vec<Option<f32>>,
    sky: f32,
    water: Option<f32>,
    cost: f32,
    // Predicted visible peaks, expressed in world coordinates relative to the pin.
    peaks: Vec<(f32, f32)>,
}

fn shape(obs: &[Option<f32>], curve: &[Option<f32>]) -> f32 {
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
) -> (Option<f32>, Vec<(f32, f32)>) {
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
    let mask = req
        .water_masks
        .get(i)
        .filter(|m| m.iter().filter(|&&v| v == 1).count() >= 3);
    let mut tp = 0;
    let mut fp = 0;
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
                observed += i32::from(v == 1);
                let down = ((row as f32 + 0.5) / 8. - 1.) * f;
                let forward = c - down * s;
                let dy = down * c + s;
                if dy <= 0. {
                    continue;
                }
                let scale = (eye - 62.) / dy;
                let dx = (-sy * forward - cy * u) * scale;
                let dz = (cy * forward - sy * u) * scale;
                let d = dx.hypot(dz);
                if d > 192.
                    || !wet_at(ox + dx, oz + dz).unwrap_or_else(|| height(ox + dx, oz + dz) <= 62.)
                {
                    continue;
                }
                let steps = (d / 4.).ceil() as i32;
                let clear = (1..steps).all(|k| {
                    let t = k as f32 / steps as f32;
                    height(ox + t * dx, oz + t * dz) < eye + (62. - eye) * t
                });
                if clear {
                    if v == 1 {
                        tp += 1;
                    } else {
                        fp += 1;
                    }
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
    let water = (observed >= 3).then(|| 2. * tp as f32 / (observed + tp + fp) as f32);
    (water, peaks)
}

fn pair(a: &Hypothesis, b: &Hypothesis, req: &SearchRequest) -> f32 {
    let gap = (distance_sq(a.pose.point(), b.pose.point()) as f32).sqrt();
    if let Some(expected) = req.separation.filter(|_| req.photo_profiles.len() == 2) {
        return ((gap - expected).abs() / 64.).min(1.);
    }
    // Only compare landmarks in overlapping frusta. Distinct views can
    // legitimately contain no shared peaks.
    let yaw = ((a.pose.yaw - b.pose.yaw + 180).rem_euclid(360) - 180).abs();
    let spatial = ((gap - 96.) / 85.).clamp(0., 1.);
    if yaw > 65 || a.peaks.is_empty() || b.peaks.is_empty() {
        return spatial;
    }
    let closest = a
        .peaks
        .iter()
        .flat_map(|&(x, z)| b.peaks.iter().map(move |&(u, v)| (x - u).hypot(z - v)))
        .fold(f32::INFINITY, f32::min);
    0.5 * spatial + 0.5 * ((closest - 12.) / 64.).clamp(0., 1.)
}

// Bounded joint assignment over multiple plausible cameras per view.
fn choose(rows: &[Vec<Hypothesis>], req: &SearchRequest) -> (Vec<usize>, f32) {
    let mut beam = vec![(0f32, 0f32, Vec::<usize>::new())];
    let n = rows.len();
    let pairs = (n * (n - 1) / 2).max(1) as f32;
    for row in rows {
        let mut next = Vec::new();
        for (cost, penalty, ids) in beam {
            for (j, h) in row.iter().enumerate() {
                let extra = ids
                    .iter()
                    .enumerate()
                    .map(|(i, &id)| pair(&rows[i][id], h, req))
                    .sum::<f32>()
                    / pairs;
                let mut path = ids.clone();
                path.push(j);
                next.push((
                    cost + h.cost / n as f32 + 0.15 * extra,
                    penalty + extra,
                    path,
                ));
            }
        }
        next.sort_by(|a, b| a.0.total_cmp(&b.0));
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
            for &p in poses {
                project(
                    |x, z| {
                        points.insert(key(x, z));
                        Some(false)
                    },
                    req,
                    i,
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
        let mut row = Vec::new();
        for p in poses {
            let curve = engine.curve(&surface, center, i, p);
            let error = 0.7 * p.error + 0.3 * shape(&req.photo_profiles[i], &curve);
            let sky = 1. / (1. + (error.to_degrees() / 3.).powi(2));
            let (water, peaks) = project(
                |x, z| exact.get(&key(x, z)).copied(),
                req,
                i,
                p,
                center,
                raw,
            );
            let cost = 0.55 * (1. - sky) + water.map_or(0., |w| 0.30 * (1. - w));
            row.push(Hypothesis {
                pose: p,
                curve,
                sky,
                water,
                cost,
                peaks,
            });
        }
        row.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        row.truncate(12);
        if row.is_empty() {
            return Err("No camera inside the selected quadrants.".into());
        }
        rows.push(row);
    }
    let (ids, penalty) = choose(&rows, req);
    let selected: Vec<_> = ids.iter().enumerate().map(|(i, &j)| &rows[i][j]).collect();
    let poses: Vec<_> = selected.iter().map(|s| s.pose).collect();
    let previews = selected.iter().map(|s| s.curve.clone()).collect();
    let wet: Vec<_> = selected.iter().filter_map(|s| s.water).collect();
    let water = (!wet.is_empty()).then(|| wet.iter().sum::<f32>() / wet.len() as f32);
    let sky = 0.75 * selected.iter().map(|s| s.sky).sum::<f32>() / selected.len() as f32
        + 0.25 * selected.iter().map(|s| s.sky).fold(1., f32::min);
    let start = Point {
        x: center.x - 384,
        z: center.z - 384,
    };
    let grid = sample_biomes(seed, version, start, 32, 25)?;
    let mismatch = (scene::sectors(req, &poses, &grid, 25, start, 32) / 0.024).clamp(0., 1.);
    let biome = 0.65 * entry.quality as f32 / 1_000_000. + 0.35 * (1. - mismatch);
    let biome = if let Some(clue) = req.photo_coast {
        let coast = sample_biomes(
            seed,
            version,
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
    let joint = 1. - penalty;
    let mut observed_relief = 0f32;
    let mut observed_water = 0f32;
    let mut observed_vegetation = 0f32;
    let mut observed_consistency = 0f32;
    let mut observed_build_mask = 0f32;
    let mut observed_count = 0f32;
    for scene in &req.scene_features {
        observed_relief += scene.elevation_contrast * 0.35
            + scene.relief_undulating * 0.30
            + scene.relief_steep * 0.25
            + scene.cliff_ridge * 0.10;
        observed_water += scene.water_confidence * 0.45
            + scene.shoreline_confidence * 0.35
            + scene.water_visible * 0.20;
        observed_vegetation += scene.foliage_swamp * 0.35
            + scene.foliage_forest * 0.30
            + scene.foliage_taiga * 0.25
            + scene.surface_grass * 0.10;
        observed_build_mask += scene.build_mask_confidence;
        observed_count += 1.;
    }
    if observed_count > 0. {
        observed_relief /= observed_count;
        observed_water /= observed_count;
        observed_vegetation /= observed_count;
        observed_build_mask /= observed_count;
    }
    if req.scene_features.len() > 1 {
        let mut comparisons = 0.;
        for (i, a) in req.scene_features.iter().enumerate() {
            for b in &req.scene_features[i + 1..] {
                let da = (a.elevation_contrast - b.elevation_contrast).abs();
                let dw = (a.water_confidence - b.water_confidence).abs();
                let dv = (a.foliage_swamp - b.foliage_swamp).abs()
                    + (a.foliage_forest - b.foliage_forest).abs()
                    + (a.foliage_taiga - b.foliage_taiga).abs();
                observed_consistency += 1. - ((da + dw + dv / 3.).clamp(0., 1.));
                comparisons += 1.;
            }
        }
        if comparisons > 0. {
            observed_consistency /= comparisons;
        }
    } else if observed_count > 0. {
        observed_consistency = 1.;
    }
    let mut high = f32::NEG_INFINITY;
    let mut low = f32::INFINITY;
    for &height in raw {
        high = high.max(height);
        low = low.min(height);
    }
    let candidate_relief = ((high - low) / 95.).clamp(0., 1.);
    let relief_elevation_score = 1. - (candidate_relief - observed_relief).abs();
    let waterline_shore_score = if observed_water > 0. {
        water.map_or(observed_water * 0.25, |w| 1. - (w - observed_water).abs())
    } else {
        1.
    };
    let mut biome_vegetation = 0f32;
    for &id in &grid {
        biome_vegetation += match id {
            6 | 184 => observed_vegetation * 0.35,
            4 | 27 | 29 | 132 | 155 => observed_vegetation * 0.30,
            5 | 30 | 32 | 33 | 160 => observed_vegetation * 0.25,
            _ => 0.,
        };
    }
    let surface_vegetation_score = ((biome_vegetation / grid.len().max(1) as f32 * 10.)
        * (1. - observed_build_mask * 0.50))
        .clamp(0., 1.);
    let multi_clip_consistency_score = observed_consistency.clamp(0., 1.);
    let total_score = (0.20 * biome
        + 0.25 * relief_elevation_score
        + 0.20 * waterline_shore_score
        + 0.20 * surface_vegetation_score
        + 0.10 * sky
        + 0.05 * joint)
        .clamp(0., 1.);
    let score = 1. - total_score;
    let source = if req.vanilla {
        "Java base noise"
    } else {
        "Estimated heights"
    };
    VERIFIED.fetch_add(1, Ordering::Relaxed);
    Ok(Candidate {
        position: center,
        distance_from_center: (center.x as f64).hypot(center.z as f64).round() as u32,
        nearby_position: None,
        nearby_distance: None,
        terrain_fit: Some(format!("{source} · {:.1}/100 fit", 100. * score)),
        rank_score: Some(1. - score),
        climate_loss: 0.,
        signals: Some(Signals {
            biome,
            water,
            skyline: sky,
            joint,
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
    out.sort_by(|a, b| {
        a.rank_score
            .unwrap()
            .total_cmp(&b.rank_score.unwrap())
            .then_with(|| b.position.x.cmp(&a.position.x))
            .then_with(|| b.position.z.cmp(&a.position.z))
    });
    let mut deduplicated = Vec::with_capacity(req.top_k);
    for candidate in out {
        if deduplicated
            .iter()
            .any(|kept: &Candidate| distance_sq(kept.position, candidate.position) < 256 * 256)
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
