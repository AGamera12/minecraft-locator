use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const WORLD_LIMIT: i32 = 30_000_000;
const MAX_CHECKS: u64 = 12_000_000;
const MAX_RESULTS: usize = 12;
const JAVA_MULTIPLIER: u64 = 0x5deece66d;
const JAVA_MASK: u64 = (1 << 48) - 1;

#[derive(Clone, Copy, Deserialize)]
struct Observation {
    col: i32,
    row: i32,
    rotation: u8,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RotationRule {
    Java1211,
    Java1212Plus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraRequest {
    center_x: i32,
    center_z: i32,
    radius: i32,
    min_y: i32,
    max_y: i32,
    orientation: Option<u8>,
    allowed_mismatches: u8,
    rule: RotationRule,
    #[serde(default)]
    deepslate: bool,
    observations: Vec<Observation>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Match {
    x: i32,
    y: i32,
    z: i32,
    turns: u8,
    matched_blocks: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraSearch {
    candidates: Vec<Match>,
    total_matches: u64,
    checked_positions: u64,
    observations: usize,
}

#[tauri::command]
pub async fn search_camera_anchors(request: CameraRequest) -> Result<CameraSearch, String> {
    tauri::async_runtime::spawn_blocking(move || search(request))
        .await
        .map_err(|error| error.to_string())?
}

fn search(request: CameraRequest) -> Result<CameraSearch, String> {
    if !(1..=512).contains(&request.radius) {
        return Err("Choose an X/Z radius from 1 to 512 blocks.".into());
    }
    let bound = WORLD_LIMIT - request.radius - 16;
    if !(-bound..=bound).contains(&request.center_x)
        || !(-bound..=bound).contains(&request.center_z)
    {
        return Err("Move the camera search center away from the world border.".into());
    }
    let turns = validate_pattern(&request)?;
    let observations = request.observations.len();
    let side = (request.radius * 2 + 1) as u64;
    let checked_positions =
        side * side * (request.max_y - request.min_y + 1) as u64 * turns.len() as u64;
    if checked_positions > MAX_CHECKS {
        return Err("This range is too large for a local scan. Narrow X/Z or floor Y, or set a known grid direction.".into());
    }

    let min_x = request.center_x - request.radius;
    let max_x = request.center_x + request.radius;
    let min_z = request.center_z - request.radius;
    let max_z = request.center_z + request.radius;
    let distance = |x: i32, z: i32| (x - request.center_x).pow(2) + (z - request.center_z).pow(2);
    let mut total_matches = 0;
    let mut ranked = Vec::new();

    for &turn in turns {
        let readings = prepare_readings(&request, turn);
        for y in request.min_y..=request.max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let Some(errors) = matching_errors(&request, &readings, x, y, z) else {
                        continue;
                    };
                    total_matches += 1;
                    let key = (errors, distance(x, z), x, y, z, turn);
                    let place =
                        ranked.partition_point(|entry: &((u8, i32, i32, i32, i32, u8), Match)| {
                            entry.0 < key
                        });
                    if place < MAX_RESULTS {
                        ranked.insert(
                            place,
                            (
                                key,
                                Match {
                                    x,
                                    y,
                                    z,
                                    turns: turn,
                                    matched_blocks: observations - usize::from(errors),
                                },
                            ),
                        );
                        if ranked.len() > MAX_RESULTS {
                            ranked.pop();
                        }
                    }
                }
            }
        }
    }

    Ok(CameraSearch {
        candidates: ranked.into_iter().map(|(_, entry)| entry).collect(),
        total_matches,
        checked_positions,
        observations,
    })
}

fn validate_pattern(request: &CameraRequest) -> Result<&'static [u8], String> {
    if !(-64..=319).contains(&request.min_y)
        || !(-64..=319).contains(&request.max_y)
        || request.max_y < request.min_y
    {
        return Err("Enter an ordered floor-block Y range from −64 to 319.".into());
    }
    let turns = match request.orientation {
        None => &[0, 1, 2, 3][..],
        Some(turn) => [0, 1, 2, 3]
            .get(turn as usize..turn as usize + 1)
            .ok_or("Choose a valid grid direction.")?,
    };
    if request.allowed_mismatches > 1 {
        return Err("Allow at most one incorrect rotation.".into());
    }
    let observations = request.observations.len();
    let minimum = 10 + usize::from(request.allowed_mismatches) * 2;
    if !(minimum..=144).contains(&observations) {
        return Err(format!("Mark at least {minimum} distinct block rotations."));
    }
    let mut positions = HashSet::new();
    if request.observations.iter().any(|entry| {
        !(0..12).contains(&entry.col)
            || !(0..12).contains(&entry.row)
            || entry.rotation > if request.deepslate { 7 } else { 3 }
            || !positions.insert((entry.col, entry.row))
    }) {
        return Err("Each marked cell needs one valid texture variant.".into());
    }

    Ok(turns)
}

type Reading = (i32, i32, u8);

fn prepare_readings(request: &CameraRequest, turn: u8) -> Vec<Reading> {
    request
        .observations
        .iter()
        .map(|entry| {
            let (dx, dz) = rotate(entry.col, entry.row, turn);
            (
                dx,
                dz,
                expected_variant(entry.rotation, turn, request.deepslate),
            )
        })
        .collect()
}

#[inline]
fn matching_errors(
    request: &CameraRequest,
    readings: &[Reading],
    x: i32,
    y: i32,
    z: i32,
) -> Option<u8> {
    let mut errors = 0;
    for &(dx, dz, variant) in readings {
        errors += u8::from(block_rotation(x + dx, y, z + dz, request.rule) != variant);
        if errors > request.allowed_mismatches {
            return None;
        }
    }
    Some(errors)
}

fn expected_variant(reading: u8, turn: u8, deepslate: bool) -> u8 {
    let rotation = (reading % 4 + turn) % 4;
    if !deepslate {
        return rotation;
    }
    // Upright deepslate alternates regular and mirrored UVs for the
    // unrotated and 180° models. A 90° world rotation is not in this model list.
    if rotation % 2 != 0 {
        return 255;
    }
    rotation + reading / 4
}

fn rotate(x: i32, z: i32, turns: u8) -> (i32, i32) {
    match turns {
        1 => (-z, x),
        2 => (-x, -z),
        3 => (z, -x),
        _ => (x, z),
    }
}

// Java's block-position hash, followed by the version's model selector.
// Four state readings use the order in the JSON blockstate variant list.
fn block_rotation(x: i32, y: i32, z: i32, rule: RotationRule) -> u8 {
    let n = i64::from(x.wrapping_mul(3_129_871)) ^ (i64::from(z) * 116_129_781) ^ i64::from(y);
    let seed = n
        .wrapping_mul(n)
        .wrapping_mul(42_317_861)
        .wrapping_add(n.wrapping_mul(11))
        >> 16;
    let mut state = (seed as u64 ^ JAVA_MULTIPLIER) & JAVA_MASK;
    state = (state.wrapping_mul(JAVA_MULTIPLIER) + 11) & JAVA_MASK;
    match rule {
        RotationRule::Java1212Plus => (state >> 46) as u8,
        RotationRule::Java1211 => {
            state = (state.wrapping_mul(JAVA_MULTIPLIER) + 11) & JAVA_MASK;
            (((state >> 16) as i32).unsigned_abs() % 4) as u8
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_selectors_match_reference_coordinates() {
        // Reference vectors from CoordsFinder's texture.rs.
        for ((x, y, z), old, new) in [
            ((0, 0, 0), 0, 2),
            ((1, 2, 3), 2, 3),
            ((-1, -2, -3), 3, 0),
            ((-538, 67, -575), 3, 1),
            ((29_999_999, 319, -29_999_999), 3, 2),
        ] {
            assert_eq!(block_rotation(x, y, z, RotationRule::Java1211), old);
            assert_eq!(block_rotation(x, y, z, RotationRule::Java1212Plus), new);
        }
    }

    #[test]
    fn finds_negative_x_anchor_with_unknown_orientation_and_one_bad_reading() {
        let (x, y, z, direction) = (-538, 67, 575, 3);
        let mut observations = Vec::new();
        for row in 0..4 {
            for col in 0..6 {
                let (dx, dz) = rotate(col, row, direction);
                let world_variant = block_rotation(x + dx, y, z + dz, RotationRule::Java1212Plus);
                observations.push(Observation {
                    col,
                    row,
                    rotation: (world_variant + 4 - direction) % 4,
                });
            }
        }
        observations[7].rotation = (observations[7].rotation + 1) % 4;
        let result = search(CameraRequest {
            center_x: -540,
            center_z: 577,
            radius: 8,
            min_y: 65,
            max_y: 69,
            orientation: None,
            allowed_mismatches: 1,
            rule: RotationRule::Java1212Plus,
            deepslate: false,
            observations,
        })
        .unwrap();
        assert_eq!(result.total_matches, 1);
        let hit = &result.candidates[0];
        assert_eq!(
            (hit.x, hit.y, hit.z, hit.turns, hit.matched_blocks),
            (x, y, z, direction, 23)
        );
    }

    #[test]
    fn javascript_version_values_deserialize() {
        for (value, wanted) in [(r#""java1211""#, 0), (r#""java1212_plus""#, 2)] {
            let rule = serde_json::from_str::<RotationRule>(value).unwrap();
            assert_eq!(block_rotation(0, 0, 0, rule), wanted);
        }
    }

    #[test]
    fn built_in_example_has_one_exact_rotation_match() {
        let observations = [
            2, 0, 3, 1, 3, 0, 1, 0, 0, 1, 0, 2, 0, 2, 0, 3, 0, 3, 3, 2, 0, 0, 2, 1,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, rotation)| Observation {
            col: (i % 6) as i32,
            row: (i / 6) as i32,
            rotation,
        })
        .collect();
        let result = search(CameraRequest {
            center_x: -540,
            center_z: 577,
            radius: 8,
            min_y: 65,
            max_y: 69,
            orientation: None,
            allowed_mismatches: 0,
            rule: RotationRule::Java1212Plus,
            deepslate: false,
            observations,
        })
        .unwrap();
        assert_eq!(result.total_matches, 1);
        let hit = &result.candidates[0];
        assert_eq!(
            (hit.x, hit.y, hit.z, hit.turns, hit.matched_blocks),
            (-538, 67, 575, 3, 24)
        );
    }

    #[test]
    fn deepslate_top_preserves_mirror_and_model_order() {
        assert_eq!(expected_variant(0, 0, true), 0);
        assert_eq!(expected_variant(4, 0, true), 1);
        assert_eq!(expected_variant(2, 0, true), 2);
        assert_eq!(expected_variant(6, 0, true), 3);
        assert_eq!(expected_variant(5, 1, true), 3);
        assert_eq!(expected_variant(3, 1, true), 0);
        assert_eq!(expected_variant(0, 1, true), 255);
    }

    #[test]
    fn rejects_duplicate_blocks_and_unbounded_work() {
        let mut request = CameraRequest {
            center_x: 0,
            center_z: 0,
            radius: 16,
            min_y: 60,
            max_y: 65,
            orientation: None,
            allowed_mismatches: 0,
            rule: RotationRule::Java1212Plus,
            deepslate: false,
            observations: vec![
                Observation {
                    col: 0,
                    row: 0,
                    rotation: 0
                };
                16
            ],
        };
        assert!(
            search(CameraRequest {
                observations: request.observations.clone(),
                ..request
            })
            .is_err()
        );
        request.radius = 512;
        request.min_y = -64;
        request.max_y = 319;
        request.observations = (0..12)
            .map(|col| Observation {
                col,
                row: 0,
                rotation: 2,
            })
            .collect();
        assert!(matches!(search(request), Err(message) if message.contains("too large")));
    }
}

pub(crate) mod quadrants;
