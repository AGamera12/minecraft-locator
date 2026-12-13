mod biome_filter;
mod global;
mod parallel;
mod pose;
mod scene;
mod vanilla;
use std::sync::atomic::{AtomicBool, Ordering};
static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
struct SearchGuard;
impl Drop for SearchGuard {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}
#[tauri::command]
pub fn cancel_area_search() {
    CANCEL.store(true, Ordering::Release);
}
fn check_cancel() -> Result<(), String> {
    if CANCEL.load(Ordering::Acquire) {
        Err("Search cancelled.".into())
    } else {
        Ok(())
    }
}
fn all_quadrants() -> u8 {
    15
}
fn default_fov() -> f32 {
    95.
}
fn quadrant(p: Point) -> u8 {
    1 << (u8::from(p.x >= 0) + 2 * u8::from(p.z >= 0))
}
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const WORLD_LIMIT: i32 = 30_000_000;
const TILE_SIZE: i32 = 64;
const RESULT_SPACING: i32 = 128;
const MAX_RESULTS: usize = 12;

unsafe extern "C" {
    fn locator_sample_relief(
        seed: u64,
        version: i32,
        x: i32,
        z: i32,
        size: i32,
        stride: i32,
        out: *mut f32,
    ) -> i32;
    fn locator_sample_biomes(
        seed: u64,
        version: i32,
        x: i32,
        z: i32,
        stride: i32,
        size: i32,
        out: *mut i32,
    ) -> i32;
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum CoastClue {
    MostlyLand,
    WaterSurrounds,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    seed: String,
    version: String,
    center_x: i32,
    center_z: i32,
    radius: i32,
    #[serde(default)]
    features: Vec<[f32; 6]>,
    #[serde(default)]
    surfaces: Vec<[f32; 4]>,
    #[serde(default)]
    clues: Vec<(i32, i32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    biome_radius: Option<i32>,
    primary: i32,
    nearby: Option<i32>,
    nearby_distance: i32,
    #[serde(default)]
    photo_biomes: Vec<i32>,
    #[serde(default)]
    photo_relief: Vec<f32>,
    #[serde(default)]
    photo_profiles: Vec<Vec<Option<f32>>>,
    #[serde(default)]
    photo_coast: Option<CoastClue>,
    #[serde(default)]
    deep_search: bool,
    #[serde(default = "all_quadrants")]
    quadrants: u8,
    #[serde(default = "default_fov")]
    fov: f32,
    #[serde(default)]
    aspects: Vec<f32>,
    #[serde(default)]
    vanilla: bool,
    #[serde(default)]
    separation: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    water_masks: Vec<Vec<i8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global_pool: Option<Vec<global::Entry>>,
    #[serde(default)]
    verify_pool: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Point {
    x: i32,
    z: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    position: Point,
    distance_from_center: u32,
    nearby_position: Option<Point>,
    nearby_distance: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    terrain_fit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rank_score: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signals: Option<global::Signals>,
    // Absolute climate fit survives merging across tiles with unequal local competition.
    #[serde(skip)]
    climate_loss: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    skyline_previews: Vec<Vec<Option<f32>>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    poses: Vec<pose::Pose>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    seed: String,
    origin: Point,
    size: i32,
    step: i32,
    cells: Vec<u8>,
    candidates: Vec<Candidate>,
    #[serde(default)]
    surface: bool,
    #[serde(default)]
    primary_samples: usize,
    #[serde(default)]
    nearby_samples: usize,
    #[serde(default)]
    deep_checked: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    biome_tested: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    biome_passed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tiles_done: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tiles_total: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global_pool: Option<Vec<global::Entry>>,
}

#[tauri::command]
pub fn verified_finalists() -> usize {
    global::VERIFIED.load(Ordering::Relaxed)
}

#[tauri::command]
pub async fn search_biomes(request: SearchRequest) -> Result<SearchResult, String> {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("An area search is still running.".into());
    }
    let guard = SearchGuard;
    global::VERIFIED.store(0, Ordering::Relaxed);
    CANCEL.store(false, Ordering::Release);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        search(request)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[derive(Serialize)]
pub struct BiomeMap {
    origin: Point,
    size: i32,
    step: i32,
    biomes: Vec<u8>,
}

#[derive(Deserialize)]
pub struct TileRequest {
    x: i32,
    z: i32,
    step: i32,
}

#[tauri::command]
pub async fn read_biome_tile(
    seed: String,
    version: String,
    tile: TileRequest,
) -> Result<BiomeMap, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if !(4..=1_048_576).contains(&tile.step) || tile.step.count_ones() != 1 {
            return Err("Invalid map resolution.".into());
        }
        let max = WORLD_LIMIT + TILE_SIZE * tile.step;
        if !(-max..=max).contains(&tile.x) || !(-max..=max).contains(&tile.z) {
            return Err("Map tile is outside the world.".into());
        }

        let seed = parse_seed(&seed)?;
        let version = parse_version(&version)?;
        let origin = Point {
            x: tile.x,
            z: tile.z,
        };
        let biomes = sample_biomes(seed, version, origin, tile.step, TILE_SIZE)?
            .into_iter()
            .map(|biome| u8::try_from(biome).unwrap_or(255))
            .collect();
        Ok(BiomeMap {
            origin,
            size: TILE_SIZE,
            step: tile.step,
            biomes,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn parse_version(version: &str) -> Result<i32, String> {
    match version {
        "1.21.1" => Ok(12101),
        "1.21.3" => Ok(12103),
        _ => Err("Choose Java 1.21.1 or 1.21.3 for biome search.".into()),
    }
}

fn validate(request: &SearchRequest) -> Result<(i64, i32, Point), String> {
    if !(1..=15).contains(&request.quadrants) {
        return Err("Select one or more quadrants in the search square.".into());
    }
    if !(30.0..=110.0).contains(&request.fov)
        || request.aspects.len() > 8
        || request.aspects.iter().any(|a| !(0.1..=10.).contains(a))
        || request
            .separation
            .is_some_and(|v| !(0.0..=512.0).contains(&v))
    {
        return Err("Invalid camera settings.".into());
    }
    if request.vanilla && (!request.deep_search || request.version != "1.21.3") {
        return Err("Vanilla noise requires Java Edition 1.21.3.".into());
    }
    if !matches!(request.radius, 256 | 512 | 1024 | 2048 | 4096 | 8192) {
        return Err("Choose a supported search radius.".into());
    }
    let max_center = WORLD_LIMIT - request.radius;
    if !(-max_center..=max_center).contains(&request.center_x)
        || !(-max_center..=max_center).contains(&request.center_z)
    {
        return Err("Move the search center away from the world border.".into());
    }
    if !(32..=1024).contains(&request.nearby_distance) || request.nearby == Some(request.primary) {
        return Err("Choose a different nearby biome and a distance from 32 to 1,024.".into());
    }
    let seed = parse_seed(&request.seed)?;
    let version = parse_version(&request.version)?;
    Ok((
        seed,
        version,
        Point {
            x: request.center_x - request.radius,
            z: request.center_z - request.radius,
        },
    ))
}

fn sample_biomes(
    seed: i64,
    version: i32,
    origin: Point,
    step: i32,
    size: i32,
) -> Result<Vec<i32>, String> {
    let mut biomes = vec![0; (size * size) as usize];
    // The C sampler writes exactly size × size entries.
    let status = unsafe {
        locator_sample_biomes(
            seed as u64,
            version,
            origin.x,
            origin.z,
            step,
            size,
            biomes.as_mut_ptr(),
        )
    };
    if status != 0 {
        return Err("The biome generator could not sample this area.".into());
    }
    Ok(biomes)
}

const SKYLINE_SAMPLES: usize = 24;

// Quick pass uses the same camera model as deep search on a sparse terrain grid.
fn coast_error(samples: &[i32], clue: CoastClue) -> f32 {
    let mut sectors = [(0, 0); 8];
    let mut ocean = 0;
    for (i, &biome) in samples.iter().enumerate() {
        let water = matches!(biome, 0 | 10 | 24 | 44..=50);
        ocean += usize::from(water);
        let x = (i % 17) as f32 - 8.0;
        let z = (i / 17) as f32 - 8.0;
        if x.abs().max(z.abs()) < 2.0 {
            continue;
        }
        let bearing = z.atan2(x).rem_euclid(std::f32::consts::TAU);
        let sector = ((bearing * 8.0 / std::f32::consts::TAU).round() as usize) % 8;
        sectors[sector].0 += usize::from(water);
        sectors[sector].1 += 1;
    }
    let fraction = ocean as f32 / samples.len() as f32;
    let wet_sectors = sectors
        .iter()
        .filter(|&&(ocean, total)| ocean * 3 > total)
        .count() as f32;
    match clue {
        CoastClue::MostlyLand if fraction == 0.0 => 0.15,
        CoastClue::MostlyLand => (fraction - 0.12).abs() + 0.018 * (wet_sectors - 2.0).max(0.0),
        CoastClue::WaterSurrounds => (fraction - 0.55).abs() + 0.018 * (5.0 - wet_sectors).max(0.0),
    }
}

fn search(request: SearchRequest) -> Result<SearchResult, String> {
    let (seed, version, origin) = validate(&request)?;
    if request.vanilla
        && request
            .photo_profiles
            .iter()
            .all(|v| v.iter().flatten().count() < 16)
    {
        return Err("Vanilla search needs a readable skyline with 16 segments.".into());
    }
    if request.surfaces.len() > 8
        || request
            .surfaces
            .iter()
            .flatten()
            .any(|v| !(0.0..=1.0).contains(v))
        || request.features.len() > 8
        || request.clues.len() > 64
        || request
            .clues
            .iter()
            .any(|&(id, w)| !(0..256).contains(&id) || !(-5..=5).contains(&w))
        || request.photo_profiles.len() > 8
        || request.photo_relief.len() > 8
        || request
            .photo_profiles
            .iter()
            .any(|profile| profile.len() != SKYLINE_SAMPLES)
    {
        return Err("Supply up to eight screenshot skyline profiles.".into());
    }
    if let Some(radius) = request.biome_radius {
        if request.primary != -1 || !matches!(radius, 128 | 192 | 256 | 384 | 512) {
            return Err("Choose a supported biome filter distance for screenshot search.".into());
        }
        let mut unique = std::collections::HashSet::new();
        if request
            .clues
            .iter()
            .any(|&(id, _)| id == 255 || !unique.insert(id))
        {
            return Err("Use one rule for each surface biome.".into());
        }
    }
    if request.global_pool.is_some() {
        return global::run(&request, seed, version, origin);
    }
    let center = Point {
        x: request.center_x,
        z: request.center_z,
    };
    let step = (request.radius / 128).max(16);
    let size = request.radius * 2 / step + 1;
    // Search a halo for the secondary clue so pairs can cross the search edge.
    let halo = if request.primary == -1 {
        request.biome_radius.unwrap_or(192).max(192) / step
    } else if request.nearby.is_some() || !request.photo_biomes.is_empty() {
        request.nearby_distance / step
    } else {
        0
    };
    let sample_size = size + halo * 2;
    let sample_origin = Point {
        x: origin.x - halo * step,
        z: origin.z - halo * step,
    };
    let (samples, heights) = if request.primary == -1 {
        parallel::landscape(seed, version, sample_origin, step, sample_size)?
    } else {
        (
            sample_biomes(seed, version, sample_origin, step, sample_size)?,
            Vec::new(),
        )
    };
    let mut nearby_rows = vec![Vec::new(); sample_size as usize];
    if let Some(nearby) = request.nearby {
        for (row, biomes) in samples.chunks_exact(sample_size as usize).enumerate() {
            let z = sample_origin.z + row as i32 * step;
            if !(-WORLD_LIMIT..=WORLD_LIMIT).contains(&z) {
                continue;
            }
            nearby_rows[row].extend(biomes.iter().enumerate().filter_map(|(column, &biome)| {
                let x = sample_origin.x + column as i32 * step;
                (biome == nearby && (-WORLD_LIMIT..=WORLD_LIMIT).contains(&x))
                    .then_some(column as i32)
            }));
        }
    }
    if request.photo_biomes.len() > 20 {
        return Err("Use at most 20 additional biome clues.".into());
    }
    let photo_rows: Vec<Vec<Vec<i32>>> = request
        .photo_biomes
        .iter()
        .map(|&clue| {
            samples
                .chunks_exact(sample_size as usize)
                .enumerate()
                .map(|(row, biomes)| {
                    biomes
                        .iter()
                        .enumerate()
                        .filter_map(|(column, &biome)| {
                            let point = grid_point(sample_origin, column as i32, row as i32, step);
                            (biome == clue
                                && (-WORLD_LIMIT..=WORLD_LIMIT).contains(&point.x)
                                && (-WORLD_LIMIT..=WORLD_LIMIT).contains(&point.z))
                            .then_some(column as i32)
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let nearby_samples = nearby_rows.iter().map(Vec::len).sum();
    let mut cells = Vec::with_capacity((size * size) as usize);
    let mut matches = Vec::new();
    let mut primary_samples = 0;
    for row in 0..size {
        for col in 0..size {
            let biome = samples[((row + halo) * sample_size + col + halo) as usize];
            let point = grid_point(origin, col, row, step);
            if request.quadrants & quadrant(point) == 0 {
                cells.push(0);
                continue;
            }
            if biome != request.primary {
                cells.push(if request.nearby == Some(biome) { 2 } else { 0 });
                continue;
            }

            cells.push(1);
            primary_samples += 1;

            let nearby = if request.nearby.is_some() {
                let Some((x, z)) = find_nearby(
                    &nearby_rows,
                    row + halo,
                    col + halo,
                    request.nearby_distance,
                    step,
                ) else {
                    continue;
                };
                Some(grid_point(sample_origin, x, z, step))
            } else {
                None
            };
            let photo_distance = photo_rows.iter().try_fold(0, |sum, rows| {
                let (x, z) =
                    find_nearby(rows, row + halo, col + halo, request.nearby_distance, step)?;
                Some(sum + distance_sq(point, grid_point(sample_origin, x, z, step)))
            });
            if let Some(photo_distance) = photo_distance {
                matches.push((point, nearby, photo_distance));
            }
        }
    }
    matches.sort_by_key(|(point, nearby, photo_distance)| {
        (
            nearby.map_or(0, |other| distance_sq(*point, other)) + photo_distance,
            distance_sq(*point, center),
        )
    });
    let automatic = request.primary == -1;
    let mut tested = 0;
    if automatic {
        matches = scene::proposals(
            &mut tested,
            &request,
            &samples,
            &heights,
            sample_size,
            sample_origin,
            step,
        )?;
        primary_samples = matches.len();
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut deep_checked = 0;
    let visual = !request.photo_relief.is_empty() || request.photo_coast.is_some();
    let mut by_center = Vec::new();
    if visual && request.deep_search && !automatic {
        by_center = matches.clone();
        by_center.sort_by_key(|(point, _, _)| distance_sq(*point, center));
    }
    let mut add = |entries: Vec<(Point, Option<Point>, i32)>, limit: usize| {
        let mut entries = entries;
        // Interleave quadrants while preserving the original order within each.
        if request.quadrants != 15 || visual {
            let mut counts = [0usize; 9];
            entries.sort_by_cached_key(|(p, _, _)| {
                let slot = &mut counts[quadrant(*p) as usize];
                *slot += 1;
                *slot
            });
        }
        for (position, nearby_position, geographic_cost) in entries {
            if candidates.len() >= limit {
                break;
            }
            if candidates
                .iter()
                .any(|entry| distance_sq(entry.position, position) < RESULT_SPACING.pow(2))
            {
                continue;
            }
            candidates.push(Candidate {
                position,
                distance_from_center: rounded_distance(position, center),
                nearby_position,
                nearby_distance: nearby_position.map(|nearby| rounded_distance(position, nearby)),
                terrain_fit: None,
                rank_score: None,
                signals: None,
                climate_loss: if automatic {
                    geographic_cost as f32 / 10000.
                } else {
                    0.
                },
                skyline_previews: Vec::new(),
                poses: vec![],
            });
        }
    };
    if visual && request.deep_search {
        if !automatic {
            add(by_center, 24);
        }
        add(matches, 96);
    } else {
        add(matches, if visual { 48 } else { MAX_RESULTS });
    }
    if visual && !candidates.is_empty() {
        let deadline = Instant::now() + Duration::from_secs(9 * 60 + 30);
        let target = request.photo_relief.iter().copied().sum::<f32>()
            / request.photo_relief.len().max(1) as f32;
        let mut ranked = Vec::with_capacity(candidates.len());
        if request.vanilla && !pose::Engine::new(&request, 16).usable() {
            return Err("Vanilla search needs a readable skyline with 16 segments.".into());
        }
        let points: Vec<_> = candidates.iter().map(|c| c.position).collect();
        let quick = parallel::evaluate(&request, seed, version, &points, 16)?;
        for (prior, (mut candidate, evaluation)) in candidates.into_iter().zip(quick).enumerate() {
            check_cancel()?;
            let p = candidate.position;
            let skyline = evaluation.fit;
            let relief = evaluation.relief;
            let difference = (target - relief).abs();
            candidate.terrain_fit = Some(
                if difference < 0.14 {
                    "Similar relief"
                } else if difference < 0.3 {
                    "Somewhat different relief"
                } else {
                    "Different relief"
                }
                .into(),
            );
            let mut rank = if let Some(skyline) = skyline {
                let (skyline, poses, previews) = skyline;
                if !request.deep_search {
                    candidate.poses = poses;
                    candidate.skyline_previews = previews;
                }
                candidate.terrain_fit = Some(
                    if skyline < 0.04 {
                        "Similar skyline"
                    } else if skyline < 0.075 {
                        "Somewhat different skyline"
                    } else {
                        "Different skyline"
                    }
                    .into(),
                );
                skyline + 0.05 * difference
            } else {
                difference
            };
            if let Some(clue) = request.photo_coast {
                let origin = Point {
                    x: p.x - 128,
                    z: p.z - 128,
                };
                let ocean_error = coast_error(&sample_biomes(seed, version, origin, 16, 17)?, clue);
                let coast_note = if ocean_error < 0.10 {
                    "Coast clue fits"
                } else {
                    "Coast clue weaker"
                };
                candidate.terrain_fit = Some(if request.photo_relief.is_empty() {
                    coast_note.into()
                } else {
                    format!(
                        "{} · {coast_note}",
                        candidate.terrain_fit.as_deref().unwrap_or_default()
                    )
                });
                rank = if request.photo_relief.is_empty() {
                    ocean_error
                } else {
                    rank + 0.15 * ocean_error
                };
            }
            if automatic {
                rank += 0.0007 * prior as f32;
                if !request.deep_search {
                    rank += candidate.climate_loss * 0.025;
                }
            }
            ranked.push((rank, candidate));
        }
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Recheck representatives of different areas before committing the top positions.
        // Overlapping pins can cover different camera locations. Deduplicate after fitting.
        let mut engine = pose::Engine::new(&request, 4);
        let mut worker = None;
        // Preserve the detailed search budget as more quadrants are included.
        let limit = if request.vanilla {
            8
        } else {
            24 * request.quadrants.count_ones() as usize
        };
        let mut order: Vec<_> = (0..ranked.len()).collect();
        let mut counts = [0; 9];
        order.sort_by_cached_key(|&i| {
            let slot = &mut counts[quadrant(ranked[i].1.position) as usize];
            *slot += 1;
            *slot
        });
        let mut fits = if request.deep_search && !request.vanilla && engine.usable() {
            let points: Vec<_> = order
                .iter()
                .take(limit)
                .map(|&i| ranked[i].1.position)
                .collect();
            parallel::evaluate(&request, seed, version, &points, 4)?.into_iter()
        } else {
            Vec::new().into_iter()
        };
        for index in order {
            check_cancel()?;
            if !request.deep_search
                || !engine.usable()
                || deep_checked >= limit
                || Instant::now() >= deadline
            {
                break;
            }
            let (rank, candidate) = &mut ranked[index];
            let p = candidate.position;
            let grid_center = Point {
                x: p.x.div_euclid(4) * 4,
                z: p.z.div_euclid(4) * 4,
            };
            let fit = if request.vanilla {
                if worker.is_none() {
                    worker = Some(vanilla::Vanilla::launch(seed)?);
                }
                let height = worker.as_mut().unwrap().sample(grid_center)?;
                engine.search(&height, grid_center, &request)
            } else {
                let Some(evaluation) = fits.next() else {
                    break;
                };
                evaluation.fit
            };
            if let Some((error, poses, preview)) = fit {
                let coast = if let Some(clue) = request.photo_coast {
                    coast_error(
                        &sample_biomes(
                            seed,
                            version,
                            Point {
                                x: p.x - 128,
                                z: p.z - 128,
                            },
                            16,
                            17,
                        )?,
                        clue,
                    )
                } else {
                    0.
                };
                *rank = error
                    + 0.03 * coast
                    + if automatic {
                        scene::joint(&poses)
                            + scene::sectors(
                                &request,
                                &poses,
                                &samples,
                                sample_size,
                                sample_origin,
                                step,
                            )
                            + 0.12 * *rank
                            + candidate.climate_loss * 0.025
                    } else {
                        0.
                    };
                candidate.poses = poses;
                candidate.skyline_previews = preview;
                candidate.terrain_fit = Some(format!(
                    "{} · {:.2}° skyline error · {:.2}° combined",
                    if request.vanilla {
                        "Java noise"
                    } else {
                        "Estimated heights"
                    },
                    (candidate.poses.iter().map(|p| p.error).sum::<f32>()
                        / candidate.poses.len() as f32)
                        .to_degrees(),
                    rank.to_degrees()
                ));

                deep_checked += 1;
            }
        }
        check_cancel()?;
        ranked.sort_by(|a, b| {
            a.1.skyline_previews
                .is_empty()
                .cmp(&b.1.skyline_previews.is_empty())
                .then_with(|| a.0.total_cmp(&b.0))
        });
        candidates = Vec::new();
        for (score, mut candidate) in ranked {
            candidate.rank_score = Some(score);
            if visual
                && candidates.iter().any(|other: &Candidate| {
                    distance_sq(other.position, candidate.position)
                        < if automatic { 160 * 160 } else { 256 * 256 }
                        || (!candidate.poses.is_empty()
                            && candidate.poses.len() == other.poses.len()
                            && candidate
                                .poses
                                .iter()
                                .zip(&other.poses)
                                .all(|(a, b)| distance_sq(a.point(), b.point()) < 64 * 64))
                })
            {
                continue;
            }
            candidates.push(candidate);
            if candidates.len() == MAX_RESULTS * request.quadrants.count_ones() as usize {
                break;
            }
        }
    }
    Ok(SearchResult {
        seed: seed.to_string(),
        origin,
        size,
        step,
        cells,
        candidates,
        surface: true,
        primary_samples,
        nearby_samples,
        deep_checked,
        biome_tested: request.biome_radius.map(|_| tested),
        biome_passed: request.biome_radius.map(|_| primary_samples as u64),
        tiles_done: None,
        tiles_total: None,
        global_pool: None,
    })
}

fn parse_seed(value: &str) -> Result<i64, String> {
    if value.trim().is_empty() {
        return Err("Enter a world seed.".into());
    }
    if let Ok(seed) = value.trim().parse::<i64>() {
        return Ok(seed);
    }
    // Java String.hashCode uses signed 32-bit overflow and UTF-16 code units.
    Ok(i64::from(value.encode_utf16().fold(0_i32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(i32::from(unit))
    })))
}

fn find_nearby(rows: &[Vec<i32>], row: i32, col: i32, limit: i32, step: i32) -> Option<(i32, i32)> {
    let reach = limit / step;
    let mut best = None;
    let mut best_distance = limit.pow(2) + 1;
    for z in (row - reach).max(0)..=(row + reach).min(rows.len() as i32 - 1) {
        let columns = &rows[z as usize];
        let split = columns.partition_point(|&x| x < col);
        // Only the two bordering columns can be the closest in this row.
        for &x in columns[split.saturating_sub(1)..(split + 1).min(columns.len())].iter() {
            let distance = ((x - col).pow(2) + (z - row).pow(2)) * step.pow(2);
            if distance < best_distance {
                best = Some((x, z));
                best_distance = distance;
            }
        }
    }
    best
}

fn grid_point(origin: Point, col: i32, row: i32, step: i32) -> Point {
    Point {
        x: origin.x + col * step,
        z: origin.z + row * step,
    }
}

fn distance_sq(a: Point, b: Point) -> i32 {
    (a.x - b.x).pow(2) + (a.z - b.z).pow(2)
}

fn rounded_distance(a: Point, b: Point) -> u32 {
    f64::from(distance_sq(a, b)).sqrt().round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_seed_zero_river_near_plains_search_is_unchanged() {
        let result = search(SearchRequest {
            seed: "0".into(),
            version: "1.21.1".into(),
            center_x: 0,
            center_z: 0,
            radius: 512,
            features: vec![],
            surfaces: vec![],
            clues: vec![],
            biome_radius: None,
            primary: 7,
            nearby: Some(1),
            nearby_distance: 256,
            photo_biomes: vec![],
            photo_relief: vec![],
            photo_profiles: vec![],
            photo_coast: None,
            quadrants: 15,
            fov: 95.,
            aspects: vec![],
            vanilla: false,
            separation: None,
            water_masks: vec![],
            global_pool: None,
            verify_pool: false,
            deep_search: false,
        })
        .unwrap();

        assert!(result.surface);
        assert_eq!(result.candidates.len(), 12);
        let first = &result.candidates[0];
        assert_eq!((first.position.x, first.position.z), (160, 112));
        assert_eq!(first.nearby_distance, Some(16));
    }
    #[test]
    fn extra_screenshot_clues_filter_candidates() {
        let request = |photo_biomes| SearchRequest {
            seed: "0".into(),
            version: "1.21.1".into(),
            center_x: 0,
            center_z: 0,
            radius: 512,
            features: vec![],
            surfaces: vec![],
            clues: vec![],
            biome_radius: None,
            primary: 7,
            nearby: Some(1),
            nearby_distance: 256,
            photo_biomes,
            photo_relief: vec![],
            photo_profiles: vec![],
            photo_coast: None,
            quadrants: 15,
            fov: 95.,
            aspects: vec![],
            vanilla: false,
            separation: None,
            water_masks: vec![],
            global_pool: None,
            verify_pool: false,
            deep_search: false,
        };
        let matching = search(request(vec![1])).unwrap();
        assert_eq!(matching.candidates.len(), 12);
        let impossible = search(request(vec![1, 999])).unwrap();
        assert!(impossible.candidates.is_empty());
    }
    #[test]
    fn relief_pass_scores_only_biome_matches() {
        let result = search(SearchRequest {
            seed: "0".into(),
            version: "1.21.1".into(),
            center_x: 0,
            center_z: 0,
            radius: 512,
            features: vec![],
            surfaces: vec![],
            clues: vec![],
            biome_radius: None,
            primary: 7,
            nearby: Some(1),
            nearby_distance: 256,
            photo_biomes: vec![],
            photo_relief: vec![0.4, 0.6],
            photo_profiles: vec![],
            photo_coast: None,
            quadrants: 15,
            fov: 95.,
            aspects: vec![],
            vanilla: false,
            separation: None,
            water_masks: vec![],
            global_pool: None,
            verify_pool: false,
            deep_search: true,
        })
        .unwrap();
        assert!(!result.candidates.is_empty());
        for (i, candidate) in result.candidates.iter().enumerate() {
            assert!(
                result.candidates[..i]
                    .iter()
                    .all(|other| distance_sq(other.position, candidate.position) >= 256 * 256)
            );
        }
        assert!(
            result
                .candidates
                .iter()
                .all(|candidate| candidate.terrain_fit.is_some()
                    && candidate.nearby_distance.unwrap() <= 256)
        );
    }
    #[test]
    fn confirmed_hillside_fits_mostly_land_better_than_the_lookalike() {
        let score = |z| {
            let origin = Point { x: 0, z: z - 128 };
            let samples = sample_biomes(6278007060276794354, 12103, origin, 16, 17).unwrap();
            coast_error(&samples, CoastClue::MostlyLand)
        };
        assert!(score(192) < score(832));
    }
}

#[cfg(test)]
mod accuracy_tests {
    use super::*;
    fn request() -> SearchRequest {
        serde_json::from_str(r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#).unwrap()
    }

    #[test]
    fn impossible_mix_skips_all_camera_checks() {
        let mut q = request();
        q.primary = -1;
        q.deep_search = true;
        q.photo_profiles = vec![vec![Some(0.1); 24]];
        q.photo_relief = vec![0.1];
        q.biome_radius = Some(128);
        q.clues = vec![(6, 5), (5, 5), (2, 5), (181, 5), (184, 5), (37, 5)];
        let result = search(q).unwrap();
        assert!(result.biome_tested.unwrap() > 0);
        assert_eq!(result.biome_passed, Some(0));
        assert_eq!(result.deep_checked, 0);
        assert!(result.candidates.is_empty());
    }
    #[test]
    fn old_snapshots_default_to_all_quadrants_and_original_fov() {
        let q = request();
        assert_eq!((q.quadrants, q.fov, q.vanilla), (15, 95., false));
        assert_eq!(quadrant(Point { x: 0, z: 0 }), 8);
        assert_eq!(quadrant(Point { x: -1, z: 0 }), 4);
        assert_eq!(quadrant(Point { x: 0, z: -1 }), 2);
        assert_eq!(quadrant(Point { x: -1, z: -1 }), 1);
    }

    #[test]
    fn all_nonempty_quadrant_combinations_filter_pins() {
        for mask in 1..=15 {
            let mut q = request();
            q.quadrants = mask;
            let result = search(q).unwrap();
            assert!(
                result
                    .candidates
                    .iter()
                    .all(|c| quadrant(c.position) & mask != 0)
            );
        }
        let mut q = request();
        q.quadrants = 0;
        assert!(validate(&q).is_err());
    }

    #[test]
    fn projection_keeps_gaps_and_clips_to_selected_quadrant() {
        let mut q = request();
        q.quadrants = 8;
        q.center_x = 3;
        let mut profile = vec![Some(0.0); 24];
        profile[4] = None;
        q.photo_profiles = vec![profile];
        q.aspects = vec![16. / 9.];
        let mut engine = pose::Engine::new(&q, 16);
        let grid = vec![70.; 49 * 49];
        let (error, poses, previews) = engine.search(&grid, Point { x: 0, z: 0 }, &q).unwrap();
        assert!(error.is_finite() && error < 0.03);
        assert_eq!(previews[0][4], None);
        assert_eq!(quadrant(poses[0].point()), 8);
        assert_eq!(poses[0].pitch, 0);
        assert_eq!(
            engine.search(&grid, Point { x: 0, z: 0 }, &q).unwrap().0,
            error
        );
    }
    #[test]
    fn reject_unknown_versions_and_unusable_camera_settings() {
        let mut q = request();
        q.vanilla = true;
        q.deep_search = true;
        q.version = "1.21.1".into();
        assert!(validate(&q).is_err());
        q.version = "1.21.3".into();
        q.fov = 0.;
        assert!(validate(&q).is_err());
    }
}
