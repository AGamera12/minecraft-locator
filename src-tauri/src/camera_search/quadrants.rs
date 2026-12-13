use super::{
    CameraRequest, MAX_RESULTS, Match, Reading, matching_errors, prepare_readings, validate_pattern,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{State, ipc::Channel};

const BORDER: i32 = 29_999_984;
const TILE: i32 = 256;

#[derive(Deserialize)]
pub struct QuadrantRequest {
    camera: CameraRequest,
    quadrants: u8,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    candidates: Vec<Match>,
    total_matches: u64,
    checked_positions: u64,
    covered_distance: i32,
    cancelled: bool,
}

#[derive(Default)]
pub struct QuadrantJob(Mutex<Option<Arc<AtomicBool>>>);

#[tauri::command]
pub fn cancel_camera_quadrants(job: State<'_, QuadrantJob>) {
    if let Some(cancelled) = job.0.lock().unwrap().as_ref() {
        cancelled.store(true, Relaxed);
    }
}

#[tauri::command]
pub async fn search_camera_quadrants(
    job: State<'_, QuadrantJob>,
    request: QuadrantRequest,
    progress: Channel<Progress>,
) -> Result<Progress, String> {
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut running = job.0.lock().unwrap();
        if running.is_some() {
            return Err("A quadrant search is still running.".into());
        }
        *running = Some(cancelled.clone());
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        search(request, BORDER, &cancelled, |update| {
            let _ = progress.send(update);
        })
    })
    .await;
    *job.0.lock().unwrap() = None;
    result.map_err(|error| error.to_string())?
}

fn keep(candidates: &mut Vec<Match>, candidate: Match) {
    let key = |m: &Match| {
        let distance = i64::from(m.x).pow(2) + i64::from(m.z).pow(2);
        (
            std::cmp::Reverse(m.matched_blocks),
            distance,
            m.x,
            m.y,
            m.z,
            m.turns,
        )
    };
    let index = candidates.partition_point(|match_so_far| key(match_so_far) <= key(&candidate));
    if index < MAX_RESULTS {
        candidates.insert(index, candidate);
        candidates.truncate(MAX_RESULTS);
    }
}

fn bounds(tile: i32, negative: bool, border: i32) -> (i32, i32) {
    let start = tile * TILE;
    let end = (start + TILE).min(border);
    if negative {
        (-end, -start)
    } else {
        (start, end)
    }
}

fn ring_tile(ring: i32, index: i32) -> (i32, i32) {
    if index <= ring {
        (index, ring)
    } else {
        (ring, index - ring - 1)
    }
}

fn scan_tile(
    camera: &CameraRequest,
    readings: &[(u8, Vec<Reading>)],
    bounds_x: (i32, i32),
    bounds_z: (i32, i32),
    cancelled: &AtomicBool,
) -> Progress {
    let mut result = Progress::default();
    for (turn, reading) in readings {
        for y in camera.min_y..=camera.max_y {
            for z in bounds_z.0..bounds_z.1 {
                if cancelled.load(Relaxed) {
                    return result;
                }
                for x in bounds_x.0..bounds_x.1 {
                    if let Some(errors) = matching_errors(camera, reading, x, y, z) {
                        result.total_matches += 1;
                        keep(
                            &mut result.candidates,
                            Match {
                                x,
                                y,
                                z,
                                turns: *turn,
                                matched_blocks: reading.len() - usize::from(errors),
                            },
                        );
                    }
                }
                result.checked_positions += (bounds_x.1 - bounds_x.0) as u64;
            }
        }
    }
    result
}

fn search(
    request: QuadrantRequest,
    border: i32,
    cancelled: &AtomicBool,
    publish: impl Fn(Progress) + Sync,
) -> Result<Progress, String> {
    if !(1..=15).contains(&request.quadrants) {
        return Err("Select at least one quadrant.".into());
    }
    let camera = &request.camera;
    let turns = validate_pattern(camera)?;
    let readings: Vec<_> = turns
        .iter()
        .filter_map(|&turn| {
            let readings = prepare_readings(camera, turn);
            let invalid = readings.iter().filter(|reading| reading.2 == 255).count();
            (invalid <= usize::from(camera.allowed_mismatches)).then_some((turn, readings))
        })
        .collect();
    if readings.is_empty() {
        return Err("The marked mirrored block rotations cannot fit that upper-edge direction. Check the readings or try an unknown direction.".into());
    }
    let quadrants: Vec<_> = (0..4)
        .filter(|q| request.quadrants & (1 << q) != 0)
        .collect();
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4);
    let combined = Mutex::new((Progress::default(), Instant::now()));

    for ring in 0..(border + TILE - 1) / TILE {
        if cancelled.load(Relaxed) {
            break;
        }
        let cursor = AtomicU32::new(0);
        let ring_tiles = (2 * ring + 1) as u32;
        let tasks = ring_tiles * quadrants.len() as u32;
        std::thread::scope(|scope| {
            for _ in 0..workers.min(tasks as usize) {
                scope.spawn(|| {
                    loop {
                        if cancelled.load(Relaxed) {
                            break;
                        }
                        let task = cursor.fetch_add(1, Relaxed);
                        if task >= tasks {
                            break;
                        }
                        let quadrant = quadrants[(task % quadrants.len() as u32) as usize];
                        let (tile_x, tile_z) =
                            ring_tile(ring, (task / quadrants.len() as u32) as i32);
                        let result = scan_tile(
                            camera,
                            &readings,
                            bounds(tile_x, quadrant & 1 == 0, border),
                            bounds(tile_z, quadrant & 2 == 0, border),
                            cancelled,
                        );
                        let mut aggregate = combined.lock().unwrap();
                        let found_match = !result.candidates.is_empty();
                        aggregate.0.total_matches += result.total_matches;
                        aggregate.0.checked_positions += result.checked_positions;
                        for hit in result.candidates {
                            keep(&mut aggregate.0.candidates, hit);
                        }
                        if aggregate.1.elapsed() >= Duration::from_millis(350)
                            || (found_match && aggregate.0.total_matches <= MAX_RESULTS as u64)
                        {
                            publish(aggregate.0.clone());
                            aggregate.1 = Instant::now();
                        }
                    }
                });
            }
        });
        if !cancelled.load(Relaxed) {
            combined.lock().unwrap().0.covered_distance = ((ring + 1) * TILE).min(border);
        }
    }

    let (mut aggregate, _) = combined.into_inner().unwrap();
    aggregate.cancelled = cancelled.load(Relaxed);
    Ok(aggregate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera_search::{Observation, RotationRule, block_rotation};

    #[test]
    fn rings_cover_each_tile_once_and_axes_belong_to_positive_quadrants() {
        let mut seen = std::collections::HashSet::new();
        for ring in 0..4 {
            for index in 0..2 * ring + 1 {
                assert!(seen.insert(ring_tile(ring, index)));
            }
        }
        assert_eq!(seen.len(), 16);
        assert_eq!(bounds(0, true, 500), (-256, 0));
        assert_eq!(bounds(0, false, 500), (0, 256));
        assert_eq!(bounds(1, true, 500), (-500, -256));
        assert_eq!(bounds(1, false, 500), (256, 500));
    }

    #[test]
    fn texture_only_scan_finds_the_patch_and_keeps_matches_on_cancel() {
        let x = -17;
        let z = 25;
        let y = 63;
        let rule = RotationRule::Java1212Plus;
        let observations = (0..4)
            .flat_map(|row| {
                (0..4).map(move |col| Observation {
                    col,
                    row,
                    rotation: block_rotation(x + col, y, z + row, rule),
                })
            })
            .collect();
        let camera = CameraRequest {
            center_x: 0,
            center_z: 0,
            radius: 1,
            min_y: y,
            max_y: y,
            orientation: Some(0),
            allowed_mismatches: 0,
            deepslate: false,
            rule,
            observations,
        };
        let request = QuadrantRequest {
            camera,
            quadrants: 4,
        };
        let cancelled = AtomicBool::new(false);
        let result = search(request, 300, &cancelled, |progress| {
            assert!(
                progress
                    .candidates
                    .iter()
                    .any(|m| (m.x, m.y, m.z) == (x, y, z))
            );
            cancelled.store(true, Relaxed);
        })
        .unwrap();
        assert!(result.cancelled);
        assert!(
            result
                .candidates
                .iter()
                .any(|m| (m.x, m.y, m.z) == (x, y, z))
        );
        assert_eq!(result.checked_positions, u64::from(TILE as u32).pow(2));
    }

    #[test]
    fn texture_only_scan_can_match_upright_deepslate_near_the_world_border() {
        use crate::camera_search::{expected_variant, rotate};

        let (x, y, z, turn) = (BORDER - 40, 15, -BORDER + 15, 1);
        let rule = RotationRule::Java1212Plus;
        let observations = (0..4)
            .flat_map(|row| {
                (0..4).map(move |col| {
                    let (dx, dz) = rotate(col, row, turn);
                    let model = block_rotation(x + dx, y, z + dz, rule);
                    let rotation = (0..8)
                        .find(|&r| expected_variant(r, turn, true) == model)
                        .unwrap();
                    Observation { col, row, rotation }
                })
            })
            .collect();
        let camera = CameraRequest {
            center_x: 0,
            center_z: 0,
            radius: 1,
            min_y: y,
            max_y: y,
            orientation: None,
            allowed_mismatches: 0,
            deepslate: true,
            rule,
            observations,
        };
        let readings = vec![(turn, prepare_readings(&camera, turn))];
        let result = scan_tile(
            &camera,
            &readings,
            (x - 3, x + 4),
            (z - 3, z + 4),
            &AtomicBool::new(false),
        );
        assert_eq!(result.total_matches, 1);
        let candidate = &result.candidates[0];
        assert_eq!(
            (candidate.x, candidate.y, candidate.z, candidate.turns),
            (x, y, z, turn)
        );
    }
}
