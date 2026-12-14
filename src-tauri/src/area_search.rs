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
fn default_max_coord() -> i64 {
    12_000_000
}
fn default_top_k() -> usize {
    10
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
const SUPPORTED_WORLD_SCAN_DISTANCES: [i32; 21] = [
    4_096, 8_192, 16_384, 32_768, 65_536, 131_072, 250_000, 500_000, 750_000, 1_000_000, 2_000_000,
    3_000_000, 4_000_000, 5_000_000, 7_000_000, 10_000_000, 12_000_000, 15_000_000, 20_000_000,
    25_000_000, 30_000_000,
];

unsafe extern "C" {
    fn locator_cubiomes_version(version: i32) -> i32;
    fn locator_biome_exists(version: i32, id: i32) -> i32;
    fn locator_biome_generates(version: i32, id: i32) -> i32;
    #[cfg(test)]
    fn locator_biome_dimension(id: i32) -> i32;
    fn locator_sample_relief(
        seed: u64,
        version: i32,
        dimension: i32,
        x: i32,
        z: i32,
        size: i32,
        stride: i32,
        out: *mut f32,
    ) -> i32;
    fn locator_sample_biomes(
        seed: u64,
        version: i32,
        dimension: i32,
        x: i32,
        z: i32,
        stride: i32,
        size: i32,
        out: *mut i32,
    ) -> i32;
    fn locator_structure_distance(
        seed: u64,
        version: i32,
        dimension: i32,
        kind: i32,
        x: i32,
        z: i32,
        radius: i32,
    ) -> i32;
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum CoastClue {
    MostlyLand,
    WaterSurrounds,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
enum SearchMode {
    NormalWorld,
    UnstableSmp,
}

impl Default for SearchMode {
    fn default() -> Self {
        Self::NormalWorld
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Default for Dimension {
    fn default() -> Self {
        Self::Overworld
    }
}

impl Dimension {
    fn cubiomes(self) -> i32 {
        match self {
            Self::Nether => -1,
            Self::Overworld => 0,
            Self::End => 1,
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum StructureKind {
    Village,
    RuinedPortal,
    Shipwreck,
    PillagerOutpost,
    AncientCity,
    BastionRemnant,
    NetherFortress,
    Stronghold,
    OceanMonument,
    WoodlandMansion,
    DesertPyramid,
    JungleTemple,
    SwampHut,
    EndCity,
}

impl StructureKind {
    fn cubiomes(self) -> i32 {
        match self {
            Self::Village => 0,
            Self::RuinedPortal => 1,
            Self::Shipwreck => 2,
            Self::PillagerOutpost => 3,
            Self::AncientCity => 4,
            Self::BastionRemnant => 5,
            Self::NetherFortress => 6,
            Self::Stronghold => 7,
            Self::OceanMonument => 8,
            Self::WoodlandMansion => 9,
            Self::DesertPyramid => 10,
            Self::JungleTemple => 11,
            Self::SwampHut => 12,
            Self::EndCity => 13,
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
enum StructureMode {
    Required,
    Preferred,
    Excluded,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StructureClue {
    kind: StructureKind,
    mode: StructureMode,
    radius_blocks: i32,
    #[serde(default = "default_structure_weight")]
    weight: f32,
}

fn default_structure_weight() -> f32 {
    1.0
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StructureMatch {
    kind: StructureKind,
    distance_blocks: i32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    seed: String,
    #[serde(deserialize_with = "deserialize_version")]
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
    #[serde(default = "default_max_coord")]
    max_coord: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    world_scan_distance: Option<i32>,
    #[serde(default)]
    search_mode: SearchMode,
    #[serde(default)]
    dimension: Dimension,
    #[serde(default)]
    structures: Vec<StructureClue>,
    #[serde(default)]
    structure_anchor: Option<Point>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    candidate_seeds: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    candidate_dimensions: Vec<Dimension>,
    #[serde(default)]
    min_radius: Option<i32>,
    #[serde(default)]
    max_radius: Option<i32>,
    #[serde(default)]
    cache_tiles: bool,
    #[serde(default)]
    scene_features: Vec<SceneFeatures>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global_tile_quota: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback_skyline_weight: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pre_rerank_compactness_weight: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pre_rerank_compactness_mode: Option<global::CompactnessMode>,
    #[serde(default = "default_top_k")]
    top_k: usize,
    #[serde(default)]
    debug_mode: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedVersion {
    pub requested_version: String,
    pub bundle_id: String,
    pub bundle_label: String,
    pub cubiomes_mc: i32,
    #[serde(skip)]
    version_code: i32,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum VersionInput {
    String(String),
    Signed(i64),
    Unsigned(u64),
    Float(f64),
}

fn deserialize_version<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = match VersionInput::deserialize(deserializer)? {
        VersionInput::String(version) => version,
        VersionInput::Signed(version) => version.to_string(),
        VersionInput::Unsigned(version) => version.to_string(),
        VersionInput::Float(version) => version.to_string(),
    };
    Ok(normalize_version(&raw))
}

fn normalize_version(version: &str) -> String {
    match version.trim() {
        "1204" => "1.20.4",
        "1205" => "1.20.5",
        "1206" => "1.20.6",
        "121" => "1.21",
        "1211" => "1.21.1",
        "1212" => "1.21.2",
        "1213" => "1.21.3",
        "1214" => "1.21.4",
        "1215" => "1.21.5",
        "1216" => "1.21.6",
        "1217" => "1.21.7",
        "1218" => "1.21.8",
        "1219" => "1.21.9",
        "12101" => "1.21.1",
        "12102" => "1.21.2",
        "12103" => "1.21.3",
        "12104" => "1.21.4",
        "12105" => "1.21.5",
        "12106" => "1.21.6",
        "12107" => "1.21.7",
        "12108" => "1.21.8",
        "12109" => "1.21.9",
        "12110" => "1.21.10",
        "12111" => "1.21.11",
        other => other,
    }
    .to_owned()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct SceneFeatures {
    horizon_y: f32,
    horizon_confidence: f32,
    neural_valid: Option<u8>,
    sky_fraction: f32,
    terrain_fraction: f32,
    theta_img: f32,
    camera_height: f32,
    relief_flat: f32,
    relief_undulating: f32,
    relief_steep: f32,
    elevation_contrast: f32,
    relief_confidence: f32,
    cliff_ridge: f32,
    valley_basin: f32,
    water_visible: f32,
    water_confidence: f32,
    water_observability: f32,
    shoreline_confidence: f32,
    build_mask_confidence: f32,
    surface_confidence: f32,
    foliage_swamp: f32,
    foliage_forest: f32,
    foliage_taiga: f32,
    surface_grass: f32,
    surface_mud: f32,
    surface_sand: f32,
    surface_gravel: f32,
    surface_stone: f32,
    surface_snow: f32,
    surface_water: f32,
}

impl SceneFeatures {
    fn is_valid(&self) -> bool {
        let normalized = [
            self.horizon_y,
            self.horizon_confidence,
            self.sky_fraction,
            self.terrain_fraction,
            self.camera_height,
            self.relief_flat,
            self.relief_undulating,
            self.relief_steep,
            self.elevation_contrast,
            self.relief_confidence,
            self.cliff_ridge,
            self.valley_basin,
            self.water_visible,
            self.water_confidence,
            self.water_observability,
            self.shoreline_confidence,
            self.build_mask_confidence,
            self.surface_confidence,
            self.foliage_swamp,
            self.foliage_forest,
            self.foliage_taiga,
            self.surface_grass,
            self.surface_mud,
            self.surface_sand,
            self.surface_gravel,
            self.surface_stone,
            self.surface_snow,
            self.surface_water,
        ];
        normalized
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
            && self.neural_valid.is_none_or(|value| value <= 24)
            && self.theta_img.is_finite()
            && self.theta_img.abs() <= std::f32::consts::FRAC_PI_2
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(super) struct Point {
    x: i32,
    z: i32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    position: Point,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dimension: Option<Dimension>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    structure_matches: Vec<StructureMatch>,
}

pub(super) fn point_in_radius_band(request: &SearchRequest, point: Point) -> bool {
    let distance = f64::from(point.x).hypot(f64::from(point.z));
    request
        .min_radius
        .is_none_or(|minimum| distance >= f64::from(minimum))
        && request
            .max_radius
            .is_none_or(|maximum| distance <= f64::from(maximum))
}

pub(super) fn evaluate_structures(
    request: &SearchRequest,
    seed: i64,
    version: i32,
    point: Point,
) -> Result<Option<(f32, Vec<StructureMatch>)>, String> {
    let mut matched = Vec::new();
    let mut preferred_total = 0.0;
    let mut preferred_weight = 0.0;
    for clue in &request.structures {
        check_cancel()?;
        let distance = unsafe {
            locator_structure_distance(
                seed as u64,
                version,
                request.dimension.cubiomes(),
                clue.kind.cubiomes(),
                request.structure_anchor.map_or(point.x, |anchor| anchor.x),
                request.structure_anchor.map_or(point.z, |anchor| anchor.z),
                clue.radius_blocks,
            )
        };
        if distance == -2 {
            return Err(format!(
                "{:?} is not supported in the selected Minecraft version and dimension.",
                clue.kind
            ));
        }
        match clue.mode {
            StructureMode::Required if distance < 0 => return Ok(None),
            StructureMode::Excluded if distance >= 0 => return Ok(None),
            StructureMode::Preferred if clue.weight > 0.0 => {
                preferred_total += if distance < 0 {
                    0.0
                } else if clue.radius_blocks == 0 {
                    1.0
                } else {
                    (1.0 - distance as f32 / clue.radius_blocks as f32).clamp(0.0, 1.0)
                } * clue.weight;
                preferred_weight += clue.weight;
            }
            _ => {}
        }
        if distance >= 0 {
            matched.push(StructureMatch {
                kind: clue.kind,
                distance_blocks: distance,
            });
        }
    }
    let preference = if preferred_weight > 0.0 {
        preferred_total / preferred_weight
    } else {
        0.0
    };
    Ok(Some((preference, matched)))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    seed: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    generation_bundle: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<SearchGroup>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchGroup {
    seed: String,
    dimension: Dimension,
    candidates: Vec<Candidate>,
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
    #[serde(default)]
    dimension: Dimension,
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
        let biomes = sample_biomes(seed, version, tile.dimension, origin, tile.step, TILE_SIZE)?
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

pub fn resolve_version_bundle(version: &str) -> Result<ResolvedVersion, String> {
    let requested_version = normalize_version(version);
    let (version_code, bundle_id, bundle_label) = match requested_version.as_str() {
        "1.20.4" | "1.20.5" | "1.20.6" => (
            12006,
            "bundle_1_20_4_to_1_20_6",
            "1.20.4–1.20.6 (Cherry Grove generation)",
        ),
        "1.21" | "1.21.1" | "1.21.2" | "1.21.3" => (
            12103,
            "bundle_1_21_to_1_21_3",
            "1.21–1.21.3 (Trial Chambers generation)",
        ),
        "1.21.4" | "1.21.5" | "1.21.6" | "1.21.7" | "1.21.8" | "1.21.9" | "1.21.10" | "1.21.11" => {
            (
                12111,
                "bundle_1_21_4_to_1_21_11",
                "1.21.4–1.21.11 (Pale Garden generation)",
            )
        }
        _ => {
            return Err("Choose a supported Java version from 1.20.4 through 1.21.11.".into());
        }
    };
    let cubiomes_mc = unsafe { locator_cubiomes_version(version_code) };
    if cubiomes_mc < 0 {
        return Err("The selected Java version has no Cubiomes generator mapping.".into());
    }
    Ok(ResolvedVersion {
        requested_version,
        bundle_id: bundle_id.into(),
        bundle_label: bundle_label.into(),
        cubiomes_mc,
        version_code,
    })
}

fn parse_version(version: &str) -> Result<i32, String> {
    resolve_version_bundle(version).map(|resolved| resolved.version_code)
}

fn validate(request: &SearchRequest) -> Result<(i64, i32, Point), String> {
    if request.top_k != 10 && request.top_k != 60 {
        return Err("Top-k ranking must be 10 or 60.".into());
    }
    if request.structure_anchor.is_some_and(|anchor| {
        !(-WORLD_LIMIT..=WORLD_LIMIT).contains(&anchor.x)
            || !(-WORLD_LIMIT..=WORLD_LIMIT).contains(&anchor.z)
    }) {
        return Err("Structure anchor is outside the world border.".into());
    }
    if request.debug_mode && request.top_k != 60 {
        return Err("Debug mode requires Top 60 ranking.".into());
    }
    if request.scene_features.len() > 8
        || request.scene_features.iter().any(|scene| !scene.is_valid())
    {
        return Err("Supply valid scene features for at most ten screenshots.".into());
    }
    if request
        .global_tile_quota
        .is_some_and(|quota| !(1..=60).contains(&quota))
        || request
            .fallback_skyline_weight
            .is_some_and(|weight| !weight.is_finite() || !(0.0..=1.0).contains(&weight))
        || request
            .pre_rerank_compactness_weight
            .is_some_and(|weight| !weight.is_finite() || !(0.0..=1.0).contains(&weight))
        || request.structures.len() > 14
        || request.structures.iter().any(|clue| {
            !(0..=8192).contains(&clue.radius_blocks)
                || !clue.weight.is_finite()
                || !(0.0..=1.0).contains(&clue.weight)
        })
        || request.candidate_seeds.len() > 16
        || request
            .min_radius
            .is_some_and(|radius| !(0..=30_000_000).contains(&radius))
        || request
            .max_radius
            .is_some_and(|radius| !(0..=30_000_000).contains(&radius))
        || request
            .min_radius
            .zip(request.max_radius)
            .is_some_and(|(minimum, maximum)| minimum > maximum)
    {
        return Err("Invalid search limits, structure clues, or global ranking settings.".into());
    }
    if !(1..=15).contains(&request.quadrants) {
        return Err("Select one or more quadrants in the search square.".into());
    }
    let world_scan_distance_valid = request.world_scan_distance.is_some_and(|distance| {
        SUPPORTED_WORLD_SCAN_DISTANCES.contains(&distance)
            && request.max_coord == i64::from(distance)
    });
    if !matches!(request.max_coord, 12_000_000 | 30_000_000) && !world_scan_distance_valid {
        return Err("Choose a supported world-search limit.".into());
    }
    if request
        .biome_radius
        .is_some_and(|radius| request.primary != -1 || !(128..=512).contains(&radius))
    {
        return Err("Choose a supported biome filter distance for screenshot search.".into());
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
    if request.dimension != Dimension::Overworld
        && (request.vanilla
            || request.primary == -1
            || !request.photo_profiles.is_empty()
            || !request.photo_relief.is_empty()
            || request.photo_coast.is_some())
    {
        return Err(
            "Screenshot terrain verification currently requires the Overworld; Nether and End biome/structure searches are supported.".into(),
        );
    }
    if !matches!(request.radius, 256 | 512 | 1024 | 2048 | 4096 | 8192) {
        return Err("Choose a supported search radius.".into());
    }
    if request.world_scan_distance.is_some() && !world_scan_distance_valid {
        return Err("Choose a supported distance from the world origin.".into());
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
    let mut seeds = std::collections::HashSet::new();
    seeds.insert(seed);
    for candidate in &request.candidate_seeds {
        if !seeds.insert(parse_seed(candidate)?) {
            return Err("Candidate seed list contains a duplicate seed.".into());
        }
    }
    let version = parse_version(&request.version)?;
    let resolved_version = resolve_version_bundle(&request.version)?;
    let mut biome_ids = Vec::new();
    if request.primary >= 0 {
        biome_ids.push(request.primary);
    }
    biome_ids.extend(request.nearby);
    biome_ids.extend(request.photo_biomes.iter().copied());
    biome_ids.extend(request.clues.iter().map(|(id, _)| *id));
    for id in biome_ids {
        if unsafe { locator_biome_exists(version, id) } == 0 {
            if id == 186 {
                let min_bundle = biome_filter::BIOMES
                    .iter()
                    .find(|biome| biome.id == id)
                    .and_then(|biome| biome.min_version_bundle)
                    .unwrap_or("Bundle 1.21.4–1.21.11");
                return Err(format!(
                    "Pale Garden was introduced in 1.21.4 ({min_bundle})."
                ));
            }
        } else if unsafe { locator_biome_generates(version, id) } == 0 {
            if let Some(biome) = biome_filter::BIOMES.iter().find(|biome| biome.id == id) {
                if biome_filter::climate_tags(biome.category).is_empty() {
                    return Err(format!(
                        "Biome registry metadata is incomplete for {}.",
                        biome.key
                    ));
                }
                return Err(format!(
                    "{} ({}, {:?}) is not generated in Java {}.",
                    biome.label,
                    biome.category,
                    biome.dimension,
                    resolved_version.requested_version
                ));
            }
        }
    }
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
    dimension: Dimension,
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
            dimension.cubiomes(),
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
    let primary_seed = parse_seed(&request.seed)?;
    let mut seeds = vec![(primary_seed, primary_seed.to_string())];
    for seed in &request.candidate_seeds {
        let parsed = parse_seed(seed)?;
        if seeds.iter().any(|(value, _)| *value == parsed) {
            return Err("Candidate seed list contains a duplicate seed.".into());
        }
        seeds.push((parsed, parsed.to_string()));
    }
    if seeds.len() > 17 || request.candidate_dimensions.len() > 3 {
        return Err("Search at most 17 seeds across the three supported dimensions.".into());
    }
    let dimensions = if request.candidate_dimensions.is_empty() {
        vec![request.dimension]
    } else {
        request.candidate_dimensions.clone()
    };
    if dimensions
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>()
        .len()
        != dimensions.len()
    {
        return Err("Select each dimension at most once.".into());
    }
    let batched = seeds.len() > 1
        || dimensions.len() > 1
        || dimensions
            .first()
            .is_some_and(|dimension| *dimension != request.dimension);
    if !batched {
        let mut single = request;
        single.candidate_seeds.clear();
        single.candidate_dimensions.clear();
        return search_one(single);
    }

    let mut groups = Vec::new();
    let mut results = Vec::new();
    for (_, seed) in &seeds {
        for &dimension in &dimensions {
            check_cancel()?;
            let mut single = request.clone();
            single.seed = seed.clone();
            single.dimension = dimension;
            single.candidate_seeds.clear();
            single.candidate_dimensions.clear();
            let mut result = search_one(single)?;
            for candidate in &mut result.candidates {
                candidate.seed = Some(seed.clone());
                candidate.dimension = Some(dimension);
            }
            groups.push(SearchGroup {
                seed: seed.clone(),
                dimension,
                candidates: result.candidates.clone(),
            });
            results.push(result);
        }
    }

    let mut candidates = groups
        .iter()
        .flat_map(|group| group.candidates.iter().cloned())
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| {
        match (a.rank_score, b.rank_score) {
            (Some(a_score), Some(b_score)) => b_score.total_cmp(&a_score),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| a.distance_from_center.cmp(&b.distance_from_center))
        .then_with(|| a.position.x.cmp(&b.position.x))
        .then_with(|| a.position.z.cmp(&b.position.z))
        .then_with(|| a.seed.cmp(&b.seed))
        .then_with(|| {
            a.dimension
                .map(Dimension::cubiomes)
                .cmp(&b.dimension.map(Dimension::cubiomes))
        })
    });
    candidates.truncate(request.top_k);

    let first = results.first().ok_or("No seed/dimension search was run")?;
    let sum_optional = |get: fn(&SearchResult) -> Option<u64>| {
        let mut found = false;
        let sum = results
            .iter()
            .filter_map(|result| {
                let value = get(result);
                found |= value.is_some();
                value
            })
            .sum::<u64>();
        found.then_some(sum)
    };
    Ok(SearchResult {
        seed: first.seed.clone(),
        version: first.version.clone(),
        generation_bundle: first.generation_bundle.clone(),
        origin: candidates
            .first()
            .map_or(first.origin, |candidate| candidate.position),
        size: first.size,
        step: first.step,
        cells: first.cells.clone(),
        candidates,
        surface: first.surface,
        primary_samples: results.iter().map(|result| result.primary_samples).sum(),
        nearby_samples: results.iter().map(|result| result.nearby_samples).sum(),
        deep_checked: results.iter().map(|result| result.deep_checked).sum(),
        biome_tested: sum_optional(|result| result.biome_tested),
        biome_passed: sum_optional(|result| result.biome_passed),
        tiles_done: sum_optional(|result| result.tiles_done.map(u64::from)).map(|n| n as u32),
        tiles_total: sum_optional(|result| result.tiles_total.map(u64::from)).map(|n| n as u32),
        global_pool: None,
        groups,
    })
}

fn search_one(request: SearchRequest) -> Result<SearchResult, String> {
    let (seed, version, origin) = validate(&request)?;
    let resolved_version = resolve_version_bundle(&request.version)?;
    let structure_anchor = request.structure_anchor.unwrap_or(Point {
        x: request.center_x,
        z: request.center_z,
    });
    for clue in &request.structures {
        if unsafe {
            locator_structure_distance(
                seed as u64,
                version,
                request.dimension.cubiomes(),
                clue.kind.cubiomes(),
                structure_anchor.x,
                structure_anchor.z,
                0,
            )
        } == -2
        {
            return Err(format!(
                "{:?} is not supported in the selected Minecraft version and dimension.",
                clue.kind
            ));
        }
    }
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
        || request.scene_features.len() > 8
        || request.water_masks.len() > 8
        || request
            .water_masks
            .iter()
            .any(|mask| mask.len() != 384 || mask.iter().any(|value| !(-1..=1).contains(value)))
        || request
            .photo_profiles
            .iter()
            .any(|profile| profile.len() != SKYLINE_SAMPLES)
    {
        return Err("Supply up to eight screenshot skyline profiles.".into());
    }
    if request.biome_radius.is_some() {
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
        parallel::landscape(
            seed,
            version,
            request.dimension,
            sample_origin,
            step,
            sample_size,
            request.cache_tiles,
        )?
    } else {
        (
            std::sync::Arc::new(sample_biomes(
                seed,
                version,
                request.dimension,
                sample_origin,
                step,
                sample_size,
            )?),
            std::sync::Arc::new(Vec::new()),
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
    let mut structure_results = std::collections::HashMap::new();
    let mut filtered_matches = Vec::with_capacity(matches.len());
    for (point, nearby, cost) in matches {
        if !point_in_radius_band(&request, point) {
            continue;
        }
        let Some((preference, structures)) = evaluate_structures(&request, seed, version, point)?
        else {
            continue;
        };
        structure_results.insert((point.x, point.z), (preference, structures));
        filtered_matches.push((point, nearby, cost));
    }
    let mut matches = filtered_matches;
    matches.sort_by_key(|(point, nearby, photo_distance)| {
        (
            nearby.map_or(0, |other| distance_sq(*point, other)) + photo_distance,
            distance_sq(*point, center),
        )
    });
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
                seed: None,
                dimension: None,
                distance_from_center: rounded_distance(position, center),
                nearby_position,
                nearby_distance: nearby_position.map(|nearby| rounded_distance(position, nearby)),
                terrain_fit: None,
                rank_score: None,
                signals: None,
                climate_loss: if automatic {
                    let base = geographic_cost as f32 / 10000.;
                    let structure_score = structure_results
                        .get(&(position.x, position.z))
                        .map_or(0., |(score, _)| *score);
                    if request
                        .structures
                        .iter()
                        .any(|clue| clue.mode == StructureMode::Preferred)
                    {
                        0.9 * base + 0.1 * (1. - structure_score)
                    } else {
                        base
                    }
                } else {
                    0.
                },
                skyline_previews: Vec::new(),
                poses: vec![],
                structure_matches: structure_results
                    .get(&(position.x, position.z))
                    .map_or_else(Vec::new, |(_, matches)| matches.clone()),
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
        let relief_observed = !request.photo_relief.is_empty()
            || request
                .scene_features
                .iter()
                .any(|scene| scene.relief_confidence > 0.);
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
            let difference = if relief_observed {
                (target - relief).abs()
            } else {
                0.
            };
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
            let mut skyline_score = 0.5;
            let mut rank = if let Some((skyline, poses, previews)) = skyline {
                skyline_score = 1. / (1. + (skyline.to_degrees() / 3.).powi(2));
                candidate.poses = poses;
                candidate.skyline_previews = previews;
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
                let ocean_error = coast_error(
                    &sample_biomes(seed, version, request.dimension, origin, 16, 17)?,
                    clue,
                );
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
            let structure_score = structure_results
                .get(&(p.x, p.z))
                .map_or(0.0, |(score, _)| *score);
            if request
                .structures
                .iter()
                .any(|clue| clue.mode == StructureMode::Preferred)
            {
                rank += 0.05 * (1.0 - structure_score);
            }
            let biome_score = (1. - candidate.climate_loss).clamp(0., 1.);
            let relief_score = if relief_observed {
                global::gaussian_similarity(relief, target, 0.24)
            } else {
                0.5
            };
            let vegetation_score = if candidate.poses.is_empty() {
                0.5
            } else {
                let detail = scene::detail_costs(
                    &request,
                    &candidate.poses,
                    &samples,
                    sample_size,
                    sample_origin,
                    step,
                );
                (1. - ((detail.vegetation + detail.surface) / 0.024).clamp(0., 1.)).clamp(0., 1.)
            };
            let multi_view_confidence = if candidate.poses.len() > 1 { 1. } else { 0. };
            let viewpoint_score = global::viewpoint_coherence(&candidate.poses, request.separation);
            let consistency_score = if multi_view_confidence > 0. {
                (1. - scene::joint(&candidate.poses)).clamp(0., 1.)
            } else {
                0.5
            };
            let relief_confidence = if request.scene_features.is_empty() {
                if relief_observed { 1. } else { 0. }
            } else {
                request
                    .scene_features
                    .iter()
                    .map(|scene| scene.relief_confidence)
                    .sum::<f32>()
                    / request.scene_features.len() as f32
            };
            let vegetation_confidence = if request.scene_features.is_empty() {
                if request.features.is_empty() { 0. } else { 1. }
            } else {
                request
                    .scene_features
                    .iter()
                    .map(|scene| scene.surface_confidence)
                    .sum::<f32>()
                    / request.scene_features.len() as f32
            };
            let scene_score = global::combined_score(
                biome_score,
                relief_score,
                0.5,
                vegetation_score,
                skyline_score,
                viewpoint_score,
                consistency_score,
                relief_confidence,
                0.,
                vegetation_confidence,
                multi_view_confidence,
            );
            let total_score = if request
                .structures
                .iter()
                .any(|clue| clue.mode == StructureMode::Preferred)
            {
                0.9 * scene_score + 0.1 * structure_score
            } else {
                scene_score
            };
            candidate.signals = Some(global::Signals {
                biome: biome_score,
                structure_score,
                water: None,
                skyline: skyline_score,
                joint: viewpoint_score,
                relief_confidence,
                waterline_confidence: 0.,
                surface_confidence: vegetation_confidence,
                multi_view_confidence,
                relief_elevation_score: relief_score,
                waterline_shore_score: 0.5,
                surface_vegetation_score: vegetation_score,
                multi_clip_consistency_score: consistency_score,
                total_score,
                source: "Post-biome scene detail rerank".into(),
                anchor: candidate.position,
            });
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
            let (fit, terrain_heights) = if request.vanilla {
                if worker.is_none() {
                    worker = Some(vanilla::Vanilla::launch(seed)?);
                }
                let height = worker.as_mut().unwrap().sample(grid_center)?;
                (engine.search(&height, grid_center, &request), Some(height))
            } else {
                let Some(evaluation) = fits.next() else {
                    break;
                };
                (evaluation.fit, evaluation.heights)
            };
            if let Some((error, poses, preview)) = fit {
                let waterline = terrain_heights.as_deref().and_then(|heights| {
                    global::waterline_match(&request, grid_center, &poses, heights, &engine)
                });
                let coast = if let Some(clue) = request.photo_coast {
                    coast_error(
                        &sample_biomes(
                            seed,
                            version,
                            request.dimension,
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
                    + waterline.map_or(0., |(score, confidence)| {
                        2f32.to_radians() * (1. - score) * confidence
                    })
                    + if automatic {
                        let detail = scene::detail_costs(
                            &request,
                            &poses,
                            &samples,
                            sample_size,
                            sample_origin,
                            step,
                        );
                        scene::joint(&poses)
                            + detail.vegetation
                            + detail.surface
                            + detail.water
                                * (1. - waterline.map_or(0., |(_, confidence)| confidence))
                            + 0.12 * *rank
                            + candidate.climate_loss * 0.025
                    } else {
                        0.
                    };
                candidate.poses = poses;
                candidate.skyline_previews = preview;
                let signal = candidate.signals.get_or_insert(global::Signals {
                    biome: 0.5,
                    structure_score: 0.5,
                    water: None,
                    skyline: 0.5,
                    joint: 0.5,
                    relief_confidence: 0.,
                    waterline_confidence: 0.,
                    surface_confidence: 0.,
                    multi_view_confidence: 0.,
                    relief_elevation_score: 0.5,
                    waterline_shore_score: 0.5,
                    surface_vegetation_score: 0.5,
                    multi_clip_consistency_score: 0.5,
                    total_score: 0.5,
                    source: "Post-biome scene detail rerank".into(),
                    anchor: candidate.position,
                });
                signal.skyline = 1. / (1. + (error.to_degrees() / 3.).powi(2));
                signal.joint = global::viewpoint_coherence(&candidate.poses, request.separation);
                signal.multi_clip_consistency_score = if candidate.poses.len() > 1 {
                    (1. - scene::joint(&candidate.poses)).clamp(0., 1.)
                } else {
                    0.5
                };
                if let Some((water_score, confidence)) = waterline {
                    signal.water = Some(water_score);
                    signal.waterline_shore_score = water_score;
                    signal.waterline_confidence = confidence;
                }
                signal.multi_view_confidence = if candidate.poses.len() > 1 { 1. } else { 0. };
                signal.total_score = global::combined_score(
                    signal.biome,
                    signal.relief_elevation_score,
                    signal.waterline_shore_score,
                    signal.surface_vegetation_score,
                    signal.skyline,
                    signal.joint,
                    signal.multi_clip_consistency_score,
                    signal.relief_confidence,
                    signal.waterline_confidence,
                    signal.surface_confidence,
                    signal.multi_view_confidence,
                );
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
                .then_with(|| b.1.position.x.cmp(&a.1.position.x))
                .then_with(|| b.1.position.z.cmp(&a.1.position.z))
        });
        candidates = Vec::new();
        for (score, mut candidate) in ranked {
            candidate.rank_score = Some(score);
            if let Some(signal) = candidate.signals.as_mut() {
                signal.total_score = global::combined_score(
                    signal.biome,
                    signal.relief_elevation_score,
                    signal.waterline_shore_score,
                    signal.surface_vegetation_score,
                    signal.skyline,
                    signal.joint,
                    signal.multi_clip_consistency_score,
                    signal.relief_confidence,
                    signal.waterline_confidence,
                    signal.surface_confidence,
                    signal.multi_view_confidence,
                );
            }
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
            let result_limit = if request.top_k == 60 { 60 } else { 10 };
            if candidates.len() == result_limit {
                break;
            }
        }
    }
    Ok(SearchResult {
        seed: seed.to_string(),
        version: resolved_version.requested_version,
        generation_bundle: resolved_version.bundle_label,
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
        groups: Vec::new(),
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
    fn exact_releases_resolve_to_three_cubiomes_generation_bundles() {
        let bundle_a = ["1.20.4", "1.20.5", "1.20.6"];
        let bundle_b = ["1.21", "1.21.1", "1.21.2", "1.21.3"];
        let bundle_c = [
            "1.21.4", "1.21.5", "1.21.6", "1.21.7", "1.21.8", "1.21.9", "1.21.10", "1.21.11",
        ];
        let mapped = |versions: &[&str]| {
            versions
                .iter()
                .map(|version| resolve_version_bundle(version).unwrap().cubiomes_mc)
                .collect::<Vec<_>>()
        };
        let a = mapped(&bundle_a);
        let b = mapped(&bundle_b);
        let c = mapped(&bundle_c);
        assert!(a.iter().all(|version| *version == a[0]));
        assert!(b.iter().all(|version| *version == b[0]));
        assert!(c.iter().all(|version| *version == c[0]));
        assert_ne!(a[0], b[0]);
        assert_ne!(b[0], c[0]);
        assert!(
            bundle_a
                .iter()
                .chain(bundle_b.iter())
                .all(|version| unsafe {
                    locator_biome_exists(parse_version(version).unwrap(), 186)
                } == 0)
        );
        assert!(bundle_c.iter().all(|version| unsafe {
            locator_biome_exists(parse_version(version).unwrap(), 186)
        } != 0));

        for (alias, exact) in [
            ("1204", "1.20.4"),
            ("1211", "1.21.1"),
            ("12103", "1.21.3"),
            ("12111", "1.21.11"),
        ] {
            assert_eq!(normalize_version(alias), exact);
        }
        let numeric: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":12103,"centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        assert_eq!(numeric.version, "1.21.3");
        let float_version: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":1.21,"centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        assert_eq!(float_version.version, "1.21");
    }

    #[test]
    fn pale_garden_is_version_gated_and_registry_matches_cubiomes_and_frontend() {
        let mut old: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":186,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        assert!(matches!(
            validate(&old),
            Err(message) if message.contains("Pale Garden was introduced in 1.21.4")
        ));
        old.version = "1.21.4".into();
        assert!(validate(&old).is_ok());

        let latest = parse_version("1.21.11").unwrap();
        let frontend = include_str!("../../src/biome-registry.ts");
        let actual = (0..=186)
            .filter(|&id| unsafe { locator_biome_exists(latest, id) } != 0)
            .collect::<Vec<_>>();
        let registered = biome_filter::BIOMES
            .iter()
            .map(|biome| biome.id)
            .collect::<Vec<_>>();
        assert_eq!(registered, actual);
        for biome in biome_filter::BIOMES {
            assert!(!biome.key.is_empty());
            assert!(!biome.label.is_empty());
            assert!(!biome.category.is_empty());
            assert!(!biome_filter::climate_tags(biome.category).is_empty());
            let dimension = unsafe { locator_biome_dimension(biome.id) };
            assert_eq!(dimension, biome.dimension.cubiomes(), "{}", biome.key);
            assert!(
                frontend.contains(&format!("id: {},", biome.id)),
                "frontend registry is missing biome ID {}",
                biome.id
            );
        }
        assert_eq!(
            biome_filter::BIOMES
                .iter()
                .find(|biome| biome.id == 186)
                .unwrap()
                .min_version_bundle,
            Some("bundle_1_21_4_to_1_21_11")
        );
        assert_eq!(
            unsafe { locator_biome_generates(latest, 47) },
            0,
            "deep warm ocean is an enum ID but is not generated"
        );
    }

    #[test]
    fn cubiomes_structure_queries_validate_and_filter_required_or_excluded_clues() {
        let distance = unsafe {
            locator_structure_distance(123, 12103, Dimension::Overworld.cubiomes(), 7, 0, 0, 8192)
        };
        assert!(distance >= 0);
        assert_eq!(
            unsafe {
                locator_structure_distance(123, 12103, Dimension::Nether.cubiomes(), 7, 0, 0, 8192)
            },
            -2
        );

        let mut request: SearchRequest = serde_json::from_str(
            r#"{"seed":"123","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        request.structures = vec![StructureClue {
            kind: StructureKind::Stronghold,
            mode: StructureMode::Required,
            radius_blocks: 8192,
            weight: 1.0,
        }];
        let point = Point { x: 0, z: 0 };
        let Some((_, matches)) = evaluate_structures(&request, 123, 12103, point).unwrap() else {
            panic!("known stronghold ring should satisfy the required clue");
        };
        assert_eq!(matches[0].kind, StructureKind::Stronghold);
        assert_eq!(matches[0].distance_blocks, distance);
        request.structure_anchor = Some(point);
        let anchored = evaluate_structures(&request, 123, 12103, Point { x: 1000, z: 1000 })
            .unwrap()
            .unwrap();
        assert_eq!(anchored.1[0].distance_blocks, distance);
        request.structures[0].mode = StructureMode::Excluded;
        assert!(
            evaluate_structures(&request, 123, 12103, point)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn origin_radius_bands_are_inclusive_and_unset_limits_are_unbounded() {
        let mut request: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        let point = Point { x: 300, z: 400 };
        assert!(point_in_radius_band(&request, point));
        request.min_radius = Some(500);
        request.max_radius = Some(500);
        assert!(point_in_radius_band(&request, point));
        request.min_radius = Some(501);
        assert!(!point_in_radius_band(&request, point));
    }

    #[test]
    fn multi_seed_and_dimension_searches_return_ranked_groups() {
        let request: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","candidateSeeds":["123"],"candidateDimensions":["overworld","nether"],"version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        let result = search(request).unwrap();
        assert_eq!(result.groups.len(), 4);
        assert_eq!(result.version, "1.21.3");
        assert_eq!(
            result.generation_bundle,
            "1.21–1.21.3 (Trial Chambers generation)"
        );
        assert_eq!(
            result
                .groups
                .iter()
                .map(|group| (group.seed.as_str(), group.dimension))
                .collect::<Vec<_>>(),
            vec![
                ("0", Dimension::Overworld),
                ("0", Dimension::Nether),
                ("123", Dimension::Overworld),
                ("123", Dimension::Nether),
            ]
        );
        assert!(
            result
                .candidates
                .iter()
                .all(|candidate| candidate.seed.is_some() && candidate.dimension.is_some())
        );
    }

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
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::default(),
            scene_features: vec![],
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: None,
            pre_rerank_compactness_mode: None,
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: default_top_k(),
            debug_mode: false,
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
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::default(),
            scene_features: vec![],
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: None,
            pre_rerank_compactness_mode: None,
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: default_top_k(),
            debug_mode: false,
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
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::default(),
            scene_features: vec![],
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: None,
            pre_rerank_compactness_mode: None,
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: default_top_k(),
            debug_mode: false,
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
            let samples = sample_biomes(
                6278007060276794354,
                12103,
                Dimension::Overworld,
                origin,
                16,
                17,
            )
            .unwrap();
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
        assert_eq!(q.max_coord, 12_000_000);
        assert_eq!(q.search_mode, SearchMode::NormalWorld);
        assert_eq!(q.top_k, 10);
        assert!(q.scene_features.is_empty());
        assert_eq!(q.global_tile_quota, None);
        assert_eq!(q.fallback_skyline_weight, None);
        assert_eq!(q.pre_rerank_compactness_weight, None);
        assert_eq!(q.pre_rerank_compactness_mode, None);
        assert_eq!(q.pre_rerank_compactness_weight.unwrap_or(0.5), 0.5);
        assert_eq!(
            q.pre_rerank_compactness_mode.unwrap_or_default(),
            global::CompactnessMode::ProximityPresence
        );
        assert_eq!(quadrant(Point { x: 0, z: 0 }), 8);
        assert_eq!(quadrant(Point { x: -1, z: 0 }), 4);
        assert_eq!(quadrant(Point { x: 0, z: -1 }), 2);
        assert_eq!(quadrant(Point { x: -1, z: -1 }), 1);
    }

    #[test]
    fn global_ranking_experiment_settings_are_bounded() {
        let mut q: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        q.global_tile_quota = Some(61);
        assert!(validate(&q).is_err());
        q.global_tile_quota = Some(8);
        q.fallback_skyline_weight = Some(f32::NAN);
        assert!(validate(&q).is_err());
        q.fallback_skyline_weight = Some(0.25);
        q.pre_rerank_compactness_weight = Some(0.5);
        assert!(validate(&q).is_ok());
        q.pre_rerank_compactness_weight = Some(1.1);
        assert!(validate(&q).is_err());
        q.pre_rerank_compactness_weight = Some(f32::NAN);
        assert!(validate(&q).is_err());
    }

    #[test]
    fn origin_centered_world_scan_distances_validate() {
        let mut q: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":2048,"primary":7,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        for distance in SUPPORTED_WORLD_SCAN_DISTANCES {
            q.world_scan_distance = Some(distance);
            q.max_coord = i64::from(distance);
            assert!(validate(&q).is_ok(), "distance {distance} should be valid");
        }
        q.world_scan_distance = Some(8_000);
        q.max_coord = 8_000;
        assert!(validate(&q).is_err());
        q.world_scan_distance = None;
        assert!(validate(&q).is_err());
    }

    #[test]
    fn compactness_mode_is_opt_in_and_deserializes() {
        let default_request: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":-1,"nearby":null,"nearbyDistance":256}"#,
        )
        .unwrap();
        assert_eq!(default_request.pre_rerank_compactness_mode, None);

        let experiment_request: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":-1,"nearby":null,"nearbyDistance":256,"preRerankCompactnessMode":"proximity_presence"}"#,
        )
        .unwrap();
        assert_eq!(
            experiment_request.pre_rerank_compactness_mode,
            Some(global::CompactnessMode::ProximityPresence)
        );
    }

    #[test]
    fn full_world_limit_override_and_search_mode_deserialize() {
        let q: SearchRequest = serde_json::from_str(
            r#"{"seed":"0","version":"1.21.3","centerX":0,"centerZ":0,"radius":512,"primary":7,"nearby":null,"nearbyDistance":256,"maxCoord":30000000,"searchMode":"unstable_smp"}"#,
        )
        .unwrap();
        assert_eq!(q.max_coord, 30_000_000);
        assert_eq!(q.search_mode, SearchMode::UnstableSmp);
        assert!(validate(&q).is_ok());
    }

    #[test]
    fn normal_spawn_prior_is_bounded_and_uniform_mode_is_invariant() {
        let near = global::mode_prior(SearchMode::NormalWorld, 0, 0);
        let far = global::mode_prior(SearchMode::NormalWorld, 12_000_000, 0);
        assert_eq!(near, 1.0);
        assert!(far > 0.0 && far < near);
        assert_eq!(
            global::mode_prior(SearchMode::UnstableSmp, 0, 0),
            global::mode_prior(SearchMode::UnstableSmp, 12_000_000, 0)
        );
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

    #[test]
    fn screenshot_rules_accept_exact_200_block_radius() {
        let mut q = request();
        q.primary = -1;
        q.biome_radius = Some(200);
        q.clues = vec![(6, 5), (5, 5), (4, 5), (2, -5)];
        assert!(validate(&q).is_ok());
        q.biome_radius = Some(127);
        assert!(validate(&q).is_err());
    }

    #[test]
    fn fixture_metadata_and_four_pngs_are_present() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests_ss");
        let fixture = std::fs::read_to_string(root.join("real_coordonates.txt")).unwrap();
        let fields: std::collections::HashMap<_, _> = fixture
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        for (key, expected) in [
            ("edition", "java"),
            ("version", "1.21.3"),
            ("seed", "6278007060276794354"),
            ("quadrant", "++"),
            ("approx_target_x", "3400"),
            ("approx_target_z", "3300"),
            ("tolerance_blocks", "150"),
            ("required_biomes", "swamp,taiga,forest"),
            ("excluded_biomes", "desert"),
            ("biome_radius", "200"),
        ] {
            assert_eq!(fields[key], expected);
        }
        let mut screenshots: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        screenshots.sort();
        assert_eq!(screenshots.len(), 4);
        assert_eq!(
            screenshots,
            vec![
                "2026-12-13_17.44.16.png",
                "2026-12-13_17.44.38.png",
                "2026-12-13_17.44.50.png",
                "2026-12-13_17.45.39.png",
            ]
        );
        let measurements: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("feature_measurements.json")).unwrap())
                .unwrap();
        let cached_names = measurements["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|image| image["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            cached_names,
            screenshots.iter().map(String::as_str).collect::<Vec<_>>()
        );
        for image in measurements["images"].as_array().unwrap() {
            assert!(image["sceneFeatures"].is_object());
            assert_eq!(image["waterMask"].as_array().unwrap().len(), 384);
            assert!(image["relief"].as_f64().is_some());
        }
    }

    #[test]
    #[ignore = "release benchmark; writes src-tauri/target/benchmark_results.json"]
    fn fixture_global_search_benchmark_192_and_200() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests_ss");
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("feature_measurements.json")).unwrap())
                .unwrap();
        let fixture = std::fs::read_to_string(root.join("real_coordonates.txt")).unwrap();
        let fields: std::collections::HashMap<_, _> = fixture
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let seed = parse_seed(fields["seed"]).unwrap();
        let version = parse_version(fields["version"]).unwrap();
        let target = Point {
            x: fields["approx_target_x"].parse().unwrap(),
            z: fields["approx_target_z"].parse().unwrap(),
        };
        let tolerance = fields["tolerance_blocks"].parse::<f64>().unwrap();
        let images = metadata["images"].as_array().unwrap();
        assert_eq!(images.len(), 4);
        let features = images
            .iter()
            .map(|image| serde_json::from_value(image["features"].clone()).unwrap())
            .collect::<Vec<[f32; 6]>>();
        let surfaces = images
            .iter()
            .map(|image| serde_json::from_value(image["surfaces"].clone()).unwrap())
            .collect::<Vec<[f32; 4]>>();
        let photo_profiles = images
            .iter()
            .map(|image| serde_json::from_value(image["profile"].clone()).unwrap())
            .collect::<Vec<Vec<Option<f32>>>>();
        let scene_features = images
            .iter()
            .map(|image| {
                let mut features: SceneFeatures =
                    serde_json::from_value(image["sceneFeatures"].clone()).unwrap();
                features.neural_valid = image["neuralValid"]
                    .as_u64()
                    .map(|count| u8::try_from(count).unwrap());
                features
            })
            .collect::<Vec<SceneFeatures>>();
        let water_masks = images
            .iter()
            .map(|image| serde_json::from_value(image["waterMask"].clone()).unwrap())
            .collect::<Vec<Vec<i8>>>();
        let aspect = metadata["aspect"].as_f64().unwrap() as f32;
        let make_request = |biome_radius, pool, verify_pool| SearchRequest {
            seed: fields["seed"].into(),
            version: fields["version"].into(),
            center_x: 0,
            center_z: 0,
            radius: 8192,
            features: features.clone(),
            surfaces: surfaces.clone(),
            clues: vec![(6, 5), (5, 5), (4, 5), (2, -5)],
            biome_radius: Some(biome_radius),
            primary: -1,
            nearby: None,
            nearby_distance: 256,
            photo_biomes: vec![],
            photo_relief: vec![],
            photo_profiles: photo_profiles.clone(),
            photo_coast: None,
            deep_search: true,
            quadrants: 8,
            fov: metadata["verticalFov"].as_f64().unwrap() as f32,
            aspects: vec![aspect; 4],
            vanilla: false,
            separation: None,
            water_masks: water_masks.clone(),
            global_pool: Some(pool),
            verify_pool,
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::NormalWorld,
            scene_features: scene_features.clone(),
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: None,
            pre_rerank_compactness_mode: None,
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: default_top_k(),
            debug_mode: false,
        };
        let mut results = Vec::new();
        for biome_radius in [192, 200] {
            let started = Instant::now();
            let mut scanned = 0u64;
            let mut sieve_survivors = 0u64;
            let mut pool = Vec::new();
            let mut first_retained_within_tolerance = None;
            for index in 0..90 {
                let ring = (index as f64).sqrt().floor() as i32;
                let offset = index - ring * ring;
                let (tile_x, tile_z) = if offset <= ring {
                    (ring, offset)
                } else {
                    (2 * ring - offset, ring)
                };
                let center = Point {
                    x: (tile_x * 16_384 + 8192).min(default_max_coord() as i32 - 1 - 8192),
                    z: (tile_z * 16_384 + 8192).min(default_max_coord() as i32 - 1 - 8192),
                };
                let mut request = make_request(biome_radius, std::mem::take(&mut pool), false);
                request.center_x = center.x;
                request.center_z = center.z;
                let tile = global::run(
                    &request,
                    seed,
                    version,
                    Point {
                        x: center.x - request.radius,
                        z: center.z - request.radius,
                    },
                )
                .unwrap();
                scanned += tile.biome_tested.unwrap_or_default();
                sieve_survivors += tile.biome_passed.unwrap_or_default();
                pool = tile.global_pool.unwrap_or_default();
                if first_retained_within_tolerance.is_none()
                    && pool.iter().any(|entry| {
                        f64::from(entry.x - target.x).hypot(f64::from(entry.z - target.z))
                            <= tolerance
                    })
                {
                    first_retained_within_tolerance = Some(index + 1);
                }
            }
            let scan_ms = started.elapsed().as_secs_f64() * 1000.;
            let verify_started = Instant::now();
            let verified = global::run(
                &make_request(biome_radius, pool.clone(), true),
                seed,
                version,
                Point { x: -8192, z: -8192 },
            )
            .unwrap();
            let verify_ms = verify_started.elapsed().as_secs_f64() * 1000.;

            let nearest = pool
                .iter()
                .map(|entry| {
                    let dx = entry.x - target.x;
                    let dz = entry.z - target.z;
                    (f64::from(dx).hypot(f64::from(dz)), entry)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let mut independent_regions = Vec::<Point>::new();
            for entry in &pool {
                if independent_regions.iter().all(|region| {
                    f64::from(region.x - entry.x).hypot(f64::from(region.z - entry.z)) > 256.
                }) {
                    independent_regions.push(Point {
                        x: entry.x,
                        z: entry.z,
                    });
                }
            }
            let ranked = verified
                .candidates
                .iter()
                .enumerate()
                .find_map(|(i, candidate)| {
                    (f64::from(candidate.position.x - target.x)
                        .hypot(f64::from(candidate.position.z - target.z))
                        <= fields["tolerance_blocks"].parse::<f64>().unwrap())
                    .then_some(i + 1)
                });
            let top = verified
                .candidates
                .iter()
                .take(5)
                .map(|candidate| {
                    let mut value = serde_json::to_value(candidate).unwrap();
                    let position = &candidate.position;
                    let distance =
                        f64::from(position.x - target.x).hypot(f64::from(position.z - target.z));
                    value["errorDistance"] = serde_json::json!(distance);
                    value
                })
                .collect::<Vec<_>>();
            results.push(serde_json::json!({
                "biomeRadius": biome_radius,
                "tiles": 90,
                "sampledPins": scanned,
                "sieveSurvivors": sieve_survivors,
                "retention": {"2048": null, "512": null, "100": null, "60": pool.len(), "25": null},
                "nearestShortlistDistance": nearest.map(|v| v.0),
                "independentRegions": independent_regions.len(),
                "duplicatePinsWithin256": pool.len() - independent_regions.len(),
                "duplicatePinsMerged": 0,
                "firstRetainedWithinToleranceTile": first_retained_within_tolerance,
                "firstQualifyingRank": ranked,
                "hit64": pool.iter().any(|e| (f64::from(e.x-target.x).hypot(f64::from(e.z-target.z))) <= 64.),
                "hit32": pool.iter().any(|e| (f64::from(e.x-target.x).hypot(f64::from(e.z-target.z))) <= 32.),
                "firstQualifyingRankStatus": ranked.map_or("MISS", |_| "HIT"),
                "top5": top,
                "stage1AndPerTileRerankMs": scan_ms,
                "finalPoseVerificationMs": verify_ms,
                "stageTimingsMs": {
                    "extraction": metadata["extraction"]["elapsedMs"],
                    "stage1CoarseAndPerTileSieve": scan_ms,
                    "stage2GlobalRerank": null,
                    "stage3Pose": verify_ms
                },
                "fullQuadrant12mProjectionMs": (scan_ms / 90.) * 537_289. + verify_ms,
                "fullQuadrantProjectionNote": "Extrapolates measured per-tile scan+sieve time; not a completed full scan."
            }));
        }
        let feature_path = root.join("feature_measurements.json");
        let feature_hash = std::process::Command::new("sha256sum")
            .arg(&feature_path)
            .output()
            .unwrap();
        let feature_hash = String::from_utf8(feature_hash.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned();
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .unwrap_or_default()
            .lines()
            .find_map(|line| line.strip_prefix("model name\t: "))
            .unwrap_or("unknown")
            .to_owned();
        let memory = std::fs::read_to_string("/proc/meminfo")
            .unwrap_or_default()
            .lines()
            .find_map(|line| line.strip_prefix("MemTotal: "))
            .map(str::trim)
            .unwrap_or("unknown")
            .to_owned();
        let peak_rss = std::fs::read_to_string("/proc/self/status")
            .unwrap_or_default()
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:").map(str::trim))
            .unwrap_or("unknown")
            .to_owned();
        let artifact = serde_json::json!({
            "command": "CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo test --release --manifest-path src-tauri/Cargo.toml fixture_global_search_benchmark_192_and_200 -- --ignored --nocapture",
            "releaseBuildProfileOverrides": {
                "optLevel": 1,
                "lto": false,
                "codegenUnits": 16,
                "note": "Applied to stay within this runner's GTK compilation memory limit; timing is not a stock release-profile result."
            },
            "fixtureMode": "measurement_replay_of_live_local_ai_pixel_extraction",
            "hardware": {
                "cpu": cpu,
                "logicalProcessors": std::thread::available_parallelism().map_or(1, usize::from),
                "memory": memory,
                "peakRss": peak_rss
            },
            "pngSha256": images.iter().map(|image| image["sha256"].clone()).collect::<Vec<_>>(),
            "featureMeasurementsSha256": feature_hash,
            "extractionMs": metadata["extraction"]["elapsedMs"],
            "runs": results,
            "implementedRetentionStages": [60],
            "unimplementedRequestedRetentionStages": [2048, 512, 100, 25],
            "baselineComparison": "Not available: this checkout has no separate pre-shortlist baseline implementation."
        });
        let destination =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/benchmark_results.json");
        std::fs::write(destination, serde_json::to_vec_pretty(&artifact).unwrap()).unwrap();
    }

    #[test]
    #[ignore = "release benchmark; writes src-tauri/target/local_stage5_benchmark.json"]
    fn fixture_local_stage5_ranking() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests_ss");
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("feature_measurements.json")).unwrap())
                .unwrap();
        let fixture = std::fs::read_to_string(root.join("real_coordonates.txt")).unwrap();
        let fields: std::collections::HashMap<_, _> = fixture
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let images = metadata["images"].as_array().unwrap();
        let features = images
            .iter()
            .map(|image| serde_json::from_value(image["features"].clone()).unwrap())
            .collect::<Vec<[f32; 6]>>();
        let surfaces = images
            .iter()
            .map(|image| serde_json::from_value(image["surfaces"].clone()).unwrap())
            .collect::<Vec<[f32; 4]>>();
        let photo_profiles = images
            .iter()
            .map(|image| serde_json::from_value(image["profile"].clone()).unwrap())
            .collect::<Vec<Vec<Option<f32>>>>();
        let photo_relief = images
            .iter()
            .map(|image| image["relief"].as_f64().unwrap() as f32)
            .collect::<Vec<_>>();
        let scene_features = images
            .iter()
            .map(|image| {
                let mut features: SceneFeatures =
                    serde_json::from_value(image["sceneFeatures"].clone()).unwrap();
                features.neural_valid = image["neuralValid"]
                    .as_u64()
                    .map(|count| u8::try_from(count).unwrap());
                features
            })
            .collect::<Vec<SceneFeatures>>();
        let water_masks = images
            .iter()
            .map(|image| serde_json::from_value(image["waterMask"].clone()).unwrap())
            .collect::<Vec<Vec<i8>>>();
        let aspects = images
            .iter()
            .map(|image| image["aspect"].as_f64().unwrap() as f32)
            .collect::<Vec<_>>();
        let target = Point {
            x: fields["approx_target_x"].parse().unwrap(),
            z: fields["approx_target_z"].parse().unwrap(),
        };
        let tolerance = fields["tolerance_blocks"].parse::<f64>().unwrap();
        let mut runs = Vec::new();
        for top_k in [10, 60] {
            let request = SearchRequest {
                seed: fields["seed"].into(),
                version: fields["version"].into(),
                center_x: target.x,
                center_z: target.z,
                radius: 2048,
                features: features.clone(),
                surfaces: surfaces.clone(),
                clues: vec![(6, 5), (5, 5), (4, 5), (2, -5)],
                biome_radius: Some(200),
                primary: -1,
                nearby: None,
                nearby_distance: 256,
                photo_biomes: vec![],
                photo_relief: photo_relief.clone(),
                photo_profiles: photo_profiles.clone(),
                photo_coast: None,
                deep_search: true,
                quadrants: 8,
                fov: metadata["verticalFov"].as_f64().unwrap() as f32,
                aspects: aspects.clone(),
                vanilla: false,
                separation: None,
                water_masks: water_masks.clone(),
                global_pool: None,
                verify_pool: false,
                max_coord: default_max_coord(),
                world_scan_distance: None,
                search_mode: SearchMode::NormalWorld,
                scene_features: scene_features.clone(),
                global_tile_quota: None,
                fallback_skyline_weight: None,
                pre_rerank_compactness_weight: None,
                pre_rerank_compactness_mode: None,
                dimension: Dimension::Overworld,
                structures: vec![],
                structure_anchor: None,
                candidate_seeds: vec![],
                candidate_dimensions: vec![],
                min_radius: None,
                max_radius: None,
                cache_tiles: false,
                top_k,
                debug_mode: top_k == 60,
            };
            let started = Instant::now();
            let result = search(request).unwrap();
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.;
            let distance = |candidate: &Candidate| {
                f64::from(candidate.position.x - target.x)
                    .hypot(f64::from(candidate.position.z - target.z))
            };
            let first_qualifying_rank = result
                .candidates
                .iter()
                .position(|candidate| distance(candidate) <= tolerance)
                .map(|index| index + 1);
            let nearest = result
                .candidates
                .iter()
                .map(|candidate| distance(candidate))
                .min_by(f64::total_cmp);
            let candidates = result
                .candidates
                .iter()
                .take(5)
                .map(|candidate| {
                    serde_json::json!({
                        "position": candidate.position,
                        "distanceFromApproxTarget": distance(candidate),
                        "rankScore": candidate.rank_score,
                        "signals": candidate.signals,
                    })
                })
                .collect::<Vec<_>>();
            runs.push(serde_json::json!({
                "topK": top_k,
                "debugMode": top_k == 60,
                "candidateCount": result.candidates.len(),
                "deepChecked": result.deep_checked,
                "firstQualifyingRank": first_qualifying_rank,
                "firstQualifyingRankStatus": first_qualifying_rank.map_or("MISS", |_| "HIT"),
                "nearestCandidateDistance": nearest,
                "searchMs": elapsed_ms,
                "top5": candidates,
            }));
        }
        let artifact = serde_json::json!({
            "fixtureMode": "live_local_ai_pixel_stage5_extraction_replay",
            "biomeRadius": 200,
            "quadrant": "++",
            "deepSearch": true,
            "targetToleranceBlocks": tolerance,
            "extractionMs": metadata["extraction"]["elapsedMs"],
            "runs": runs,
        });
        let destination = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/local_stage5_benchmark.json");
        std::fs::write(destination, serde_json::to_vec_pretty(&artifact).unwrap()).unwrap();
    }

    #[test]
    #[ignore = "90-tile pruning diagnostic; writes src-tauri/target/global_target_journey.json"]
    fn fixture_global_target_tile_journey() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests_ss");
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("feature_measurements.json")).unwrap())
                .unwrap();
        let fixture = std::fs::read_to_string(root.join("real_coordonates.txt")).unwrap();
        let fields: std::collections::HashMap<_, _> = fixture
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let images = metadata["images"].as_array().unwrap();
        let target = Point {
            x: fields["approx_target_x"].parse().unwrap(),
            z: fields["approx_target_z"].parse().unwrap(),
        };
        let tolerance = fields["tolerance_blocks"].parse::<i32>().unwrap();
        let photo_profiles = images
            .iter()
            .map(|image| serde_json::from_value(image["profile"].clone()).unwrap())
            .collect::<Vec<Vec<Option<f32>>>>();
        let request_template = SearchRequest {
            seed: fields["seed"].into(),
            version: fields["version"].into(),
            center_x: 0,
            center_z: 0,
            radius: 8192,
            features: images
                .iter()
                .map(|image| serde_json::from_value(image["features"].clone()).unwrap())
                .collect(),
            surfaces: images
                .iter()
                .map(|image| serde_json::from_value(image["surfaces"].clone()).unwrap())
                .collect(),
            clues: vec![(6, 5), (5, 5), (4, 5), (2, -5)],
            biome_radius: Some(200),
            primary: -1,
            nearby: None,
            nearby_distance: 256,
            photo_biomes: vec![],
            photo_relief: vec![],
            photo_profiles,
            photo_coast: None,
            deep_search: true,
            quadrants: 8,
            fov: metadata["verticalFov"].as_f64().unwrap() as f32,
            aspects: images
                .iter()
                .map(|image| image["aspect"].as_f64().unwrap() as f32)
                .collect(),
            vanilla: false,
            separation: None,
            water_masks: images
                .iter()
                .map(|image| serde_json::from_value(image["waterMask"].clone()).unwrap())
                .collect(),
            global_pool: Some(Vec::new()),
            verify_pool: false,
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::NormalWorld,
            scene_features: images
                .iter()
                .map(|image| {
                    let mut features: SceneFeatures =
                        serde_json::from_value(image["sceneFeatures"].clone()).unwrap();
                    features.neural_valid = image["neuralValid"]
                        .as_u64()
                        .map(|count| u8::try_from(count).unwrap());
                    features
                })
                .collect(),
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: None,
            pre_rerank_compactness_mode: None,
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: default_top_k(),
            debug_mode: false,
        };

        let mut pool = Vec::new();
        let mut all_proposals = Vec::<(i32, global::Entry)>::new();
        let mut tile_reports = std::collections::HashMap::<(i32, i32), serde_json::Value>::new();
        let mut target_entry = None::<(i32, global::Entry)>;
        let mut target_score_components = None::<global::ProposalScore>;
        let mut target_proposal_trace = Vec::new();
        let mut target_drop = None;
        let mut tile_best = Vec::<(i32, global::Entry)>::new();
        for index in 0..90 {
            let ring = (index as f64).sqrt().floor() as i32;
            let offset = index - ring * ring;
            let (tile_x, tile_z) = if offset <= ring {
                (ring, offset)
            } else {
                (2 * ring - offset, ring)
            };
            let center = Point {
                x: tile_x * 16_384 + 8192,
                z: tile_z * 16_384 + 8192,
            };
            let mut request = request_template.clone();
            request.center_x = center.x;
            request.center_z = center.z;
            request.global_pool = Some(std::mem::take(&mut pool));
            let mut trace = global::RunTrace {
                target,
                tolerance,
                proposals: Vec::new(),
                entries: Vec::new(),
                score_components: Vec::new(),
            };
            let tile = global::run_with_trace(
                &request,
                parse_seed(&request.seed).unwrap(),
                parse_version(&request.version).unwrap(),
                Point {
                    x: center.x - request.radius,
                    z: center.z - request.radius,
                },
                &mut trace,
            )
            .unwrap();
            let previous_pool = request.global_pool.as_ref().unwrap();
            pool = tile.global_pool.unwrap_or_default();
            let cutoff = pool.iter().min().copied();
            let best = trace.entries.iter().max().copied();
            if let Some(best) = best {
                tile_best.push((index, best));
            }
            if target_entry.is_none() {
                target_score_components = trace
                    .score_components
                    .iter()
                    .filter(|score| {
                        distance_sq(
                            Point {
                                x: score.entry.x,
                                z: score.entry.z,
                            },
                            target,
                        ) <= tolerance * tolerance
                    })
                    .max_by_key(|score| score.entry)
                    .copied();
                target_entry = target_score_components.map(|score| (index, score.entry));
            }
            if target_proposal_trace.is_empty() && !trace.proposals.is_empty() {
                target_proposal_trace = trace
                    .proposals
                    .iter()
                    .map(|proposal| {
                        let score = proposal.loss.and_then(|_| {
                            trace
                                .score_components
                                .iter()
                                .find(|score| {
                                    score.entry.x == proposal.position.x
                                        && score.entry.z == proposal.position.z
                                })
                        });
                        serde_json::json!({
                            "position": proposal.position,
                            "distanceFromApproxTarget": f64::from(distance_sq(proposal.position, target)).sqrt(),
                            "biomeFilter": if proposal.biome_rejection.is_some() { "rejected" } else { "passed" },
                            "biomeRejectionReason": proposal.biome_rejection,
                            "sceneLoss": proposal.loss,
                            "biomeFit": score.map(|score| score.biome_fit),
                            "sceneMatch": score.map(|score| score.scene_match),
                            "structureScore": score.map(|score| score.structure_score),
                            "modePrior": score.map(|score| score.mode_prior),
                            "preRerankScore": score.map(|score| score.entry.quality as f64 / 1_000_000.),
                        })
                    })
                    .collect();
            }
            all_proposals.extend(trace.entries.iter().copied().map(|entry| (index, entry)));
            if target_drop.is_none() {
                if let Some((_, entry)) = target_entry.filter(|(_, entry)| {
                    previous_pool
                        .iter()
                        .any(|old| old.x == entry.x && old.z == entry.z)
                }) {
                    let mut simulated = std::collections::BinaryHeap::new();
                    for &old in previous_pool {
                        global::offer(&mut simulated, old);
                    }
                    for (proposal_index, &incoming) in trace.entries.iter().enumerate() {
                        let was_retained = simulated
                            .iter()
                            .any(|old| old.0.x == entry.x && old.0.z == entry.z);
                        let cutoff_before = simulated.peek().map(|old| old.0);
                        global::offer(&mut simulated, incoming);
                        let retained = simulated
                            .iter()
                            .any(|now| now.0.x == entry.x && now.0.z == entry.z);
                        if was_retained && !retained {
                            target_drop = Some(serde_json::json!({
                                "tileIndex": index,
                                "tileX": tile_x,
                                "tileZ": tile_z,
                                "evictedEntry": entry,
                                "evictingProposal": incoming,
                                "proposalOrdinalWithinTile": proposal_index + 1,
                                "cutoffImmediatelyBefore": cutoff_before,
                                "cutoffImmediatelyAfter": simulated.peek().map(|after| after.0),
                                "proposalsInTile": trace.entries.len(),
                            }));
                            break;
                        }
                    }
                }
            }
            if (-1..=1).contains(&tile_x) && (-1..=1).contains(&tile_z) {
                tile_reports.insert(
                    (tile_x, tile_z),
                    serde_json::json!({
                        "tileIndex": index,
                        "tileX": tile_x,
                        "tileZ": tile_z,
                        "tileBounds": {
                            "minX": tile_x * 16_384,
                            "maxX": (tile_x + 1) * 16_384,
                            "minZ": tile_z * 16_384,
                            "maxZ": (tile_z + 1) * 16_384,
                        },
                        "coarse": {
                            "locationsTestedAfterQuadrantAndTileBounds": tile.biome_tested,
                            "passedRequiredBiomeFilter": tile.biome_passed,
                            "rejectedByRequiredOrExcludedBiomeFilter": tile.biome_tested.unwrap_or(0) - tile.biome_passed.unwrap_or(0),
                        },
                        "localBestPreRerankEntry": best,
                        "shortlistSizeAfterTile": pool.len(),
                        "shortlistCutoffAfterTile": cutoff,
                        "targetNeighborhoodProposals": target_proposal_trace,
                        "targetNeighborhoodProposalCount": trace.proposals.len(),
                    }),
                );
            }
        }

        let best_target = target_entry
            .expect("fixture target neighborhood must produce a passing proposal")
            .1;
        let target_rank = 1 + all_proposals
            .iter()
            .filter(|(_, entry)| *entry > best_target)
            .count();
        let mut best_entry_by_position = std::collections::HashMap::new();
        for (_, entry) in &all_proposals {
            best_entry_by_position
                .entry((entry.x, entry.z))
                .and_modify(|best: &mut global::Entry| {
                    if *entry > *best {
                        *best = *entry;
                    }
                })
                .or_insert(*entry);
        }
        let unique_rank = 1 + best_entry_by_position
            .values()
            .filter(|entry| **entry > best_target)
            .count();
        let target_tile_best = tile_best.iter().find(|(index, _)| *index == 0).copied();
        let target_tile_rank = target_tile_best
            .map(|(_, entry)| 1 + tile_best.iter().filter(|(_, other)| *other > entry).count());
        let final_cutoff = pool.iter().min().copied().unwrap();
        let mut neighbor_tiles = Vec::new();
        for tile_z in -1..=1 {
            for tile_x in -1..=1 {
                let Some(mut report) = tile_reports.remove(&(tile_x, tile_z)) else {
                    neighbor_tiles.push(serde_json::json!({
                        "tileX": tile_x,
                        "tileZ": tile_z,
                        "visited": false,
                        "schedulerRejection": if tile_x < 0 || tile_z < 0 {
                            "Outside selected ++ quadrant"
                        } else {
                            "Outside first 90-tile scan prefix"
                        }
                    }));
                    continue;
                };
                report["visited"] = serde_json::json!(true);
                neighbor_tiles.push(report);
            }
        }

        let mut verify_request = request_template.clone();
        verify_request.verify_pool = true;
        verify_request.global_pool = Some(vec![best_target]);
        let verified_target = global::run(
            &verify_request,
            parse_seed(&verify_request.seed).unwrap(),
            parse_version(&verify_request.version).unwrap(),
            Point { x: 0, z: 0 },
        )
        .unwrap()
        .candidates
        .into_iter()
        .next()
        .unwrap();
        let signal = verified_target.signals.as_ref().unwrap();
        let target_center = Point {
            x: best_target.x.div_euclid(4) * 4,
            z: best_target.z.div_euclid(4) * 4,
        };
        let terrain_heights = parallel::evaluate(
            &request_template,
            parse_seed(&request_template.seed).unwrap(),
            parse_version(&request_template.version).unwrap(),
            &[target_center],
            4,
        )
        .unwrap()
        .pop()
        .unwrap()
        .heights
        .unwrap();
        let surface_heights = terrain_heights
            .iter()
            .map(|&height| height.max(62.))
            .collect::<Vec<_>>();
        let score_engine = pose::Engine::new(&request_template, 4);
        let skyline_frame_scores = verified_target
            .poses
            .iter()
            .enumerate()
            .map(|(view, pose)| {
                let source = score_engine.source_index(view);
                let curve = score_engine.curve(&surface_heights, target_center, view, *pose);
                let shape_error =
                    global::shape(&request_template.photo_profiles[source], &curve);
                let angular_error = 0.7 * pose.error + 0.3 * shape_error;
                let score =
                    1. / (1. + (angular_error.to_degrees() / 3.).powi(2));
                let confidence = global::skyline_confidence(&request_template, source);
                serde_json::json!({
                    "frame": images[source]["name"],
                    "sourceIndex": source,
                    "score": score,
                    "weightedPenalty": (1. - score) * confidence,
                    "skylineWeight": confidence,
                    "validPixelProfileColumns": request_template.photo_profiles[source].iter().flatten().count(),
                    "angularErrorDegrees": angular_error.to_degrees(),
                })
            })
            .collect::<Vec<_>>();
        let skyline_denominator = skyline_frame_scores
            .iter()
            .map(|frame| frame["skylineWeight"].as_f64().unwrap())
            .sum::<f64>();
        let skyline_weighted_penalty = skyline_frame_scores
            .iter()
            .map(|frame| frame["weightedPenalty"].as_f64().unwrap())
            .sum::<f64>()
            / skyline_denominator;
        let frame_observability = images
            .iter()
            .enumerate()
            .map(|(index, image)| {
                serde_json::json!({
                    "name": image["name"],
                    "neuralValidColumns": image["neuralValid"],
                    "pixelProfileValidColumns": request_template.photo_profiles[index].iter().flatten().count(),
                    "skylineWeight": global::skyline_confidence(&request_template, index),
                    "horizonConfidence": request_template.scene_features[index].horizon_confidence,
                })
            })
            .collect::<Vec<_>>();
        let raw_rank = serde_json::json!({
            "acceptedProposalOccurrencesAcross90Tiles": all_proposals.len(),
            "uniqueCandidateCoordinatesAcross90Tiles": best_entry_by_position.len(),
            "targetEntry": best_target,
            "targetEntryDistanceFromApproxTarget": f64::from(distance_sq(Point {x:best_target.x,z:best_target.z}, target)).sqrt(),
            "targetEntryRankAmongAllAcceptedProposalOccurrences": target_rank,
            "targetEntryRankAmongUniqueCandidateCoordinatesUsingBestObservedScore": unique_rank,
            "targetTileBestEntry": target_tile_best.map(|(_, entry)| entry),
            "targetTileBestRankAmong90TileBestEntries": target_tile_rank,
            "top60CutoffAtEnd": final_cutoff,
            "targetEntryScoreAboveFinalCutoff": best_target.quality > final_cutoff.quality,
            "targetEntryInFinalTop60": pool.iter().any(|entry| entry.x == best_target.x && entry.z == best_target.z),
            "firstTileWhereTargetEntryWasEvicted": target_drop,
        });
        let artifact = serde_json::json!({
            "targetCoordinatesInFixture": {"x": target.x, "z": target.z, "exactGroundTruthProvided": false},
            "targetTile": {"tileX": target.x.div_euclid(16_384), "tileZ": target.z.div_euclid(16_384), "width": 16_384, "tileOrderIndex": 0},
            "tileSearchRadius": 8192,
            "biomeRadius": 200,
            "biomeIds": {"swamp": 6, "taiga": 5, "forest": 4, "excludedDesert": 2},
            "quadrant": "++",
            "tilesScanned": 90,
            "neighboringTiles": neighbor_tiles,
            "targetProposalTrace": target_proposal_trace,
            "globalRankAndPruning": raw_rank,
            "verifiedScoresForBestTargetNeighborhoodEntry": {
                "globalProposalScore": signal.biome,
                "biomeFit": target_score_components.unwrap().biome_fit,
                "sceneMatch": target_score_components.unwrap().scene_match,
                "structureScore": target_score_components.unwrap().structure_score,
                "modePrior": target_score_components.unwrap().mode_prior,
                "skylineHorizon": signal.skyline,
                "reliefElevation": signal.relief_elevation_score,
                "waterlineY62Shoreline": signal.waterline_shore_score,
                "waterlineConfidence": signal.waterline_confidence,
                "crossViewConsistency": signal.multi_clip_consistency_score,
                "viewpointCoherence": signal.joint,
                "finalCombinedScore": signal.total_score,
                "candidatePosition": verified_target.position,
            },
            "frameObservability": frame_observability,
            "perFrameSkylineScores": skyline_frame_scores,
            "skylineWeightedPenaltyMean": skyline_weighted_penalty,
            "zeroNeuralFrameSkylineHandling": {
                "frame": "2026-12-13_17.45.39.png",
                "neuralValidColumns": 0,
                "pixelSkylineValidColumns": request_template.photo_profiles[3].iter().flatten().count(),
                "skylineWeight": global::skyline_confidence(&request_template, 3),
                "excludedFromSkylineDenominator": false,
                "reason": "The neural detector produced no valid columns, but the pixel fallback produced a complete usable 24-column profile; it is retained as a normal weighted view, not a zero-score observation."
            },
            "diagnosticNotes": {
                "top60ContainsCandidatesNotTiles": true,
                "targetRankAmongAllProposalOccurrencesIncludesRepeatedCoordinatesAcrossOverlappingTiles": true,
                "tileRankIsAmongTheBestPreRerankEntryPerScannedTile": true,
            }
        });
        eprintln!(
            "GLOBAL TARGET JOURNEY: {}",
            serde_json::to_string_pretty(&artifact).unwrap()
        );
        let destination = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/global_target_journey.json");
        std::fs::write(destination, serde_json::to_vec_pretty(&artifact).unwrap()).unwrap();
    }

    #[test]
    #[ignore = "90-tile quota and fallback-weight experiment; writes src-tauri/target/global_quota_experiment.json"]
    fn fixture_global_quota_and_fallback_experiment() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests_ss");
        let metadata: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("feature_measurements.json")).unwrap())
                .unwrap();
        let fixture = std::fs::read_to_string(root.join("real_coordonates.txt")).unwrap();
        let fields: std::collections::HashMap<_, _> = fixture
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let images = metadata["images"].as_array().unwrap();
        let target = Point {
            x: fields["approx_target_x"].parse().unwrap(),
            z: fields["approx_target_z"].parse().unwrap(),
        };
        let target_proposal = Point { x: 3456, z: 3200 };
        let request_template = SearchRequest {
            seed: fields["seed"].into(),
            version: fields["version"].into(),
            center_x: 0,
            center_z: 0,
            radius: 8192,
            features: images
                .iter()
                .map(|image| serde_json::from_value(image["features"].clone()).unwrap())
                .collect(),
            surfaces: images
                .iter()
                .map(|image| serde_json::from_value(image["surfaces"].clone()).unwrap())
                .collect(),
            clues: vec![(6, 5), (5, 5), (4, 5), (2, -5)],
            biome_radius: Some(200),
            primary: -1,
            nearby: None,
            nearby_distance: 256,
            photo_biomes: vec![],
            photo_relief: vec![],
            photo_profiles: images
                .iter()
                .map(|image| serde_json::from_value(image["profile"].clone()).unwrap())
                .collect(),
            photo_coast: None,
            deep_search: true,
            quadrants: 8,
            fov: metadata["verticalFov"].as_f64().unwrap() as f32,
            aspects: images
                .iter()
                .map(|image| image["aspect"].as_f64().unwrap() as f32)
                .collect(),
            vanilla: false,
            separation: None,
            water_masks: images
                .iter()
                .map(|image| serde_json::from_value(image["waterMask"].clone()).unwrap())
                .collect(),
            global_pool: Some(Vec::new()),
            verify_pool: false,
            max_coord: default_max_coord(),
            world_scan_distance: None,
            search_mode: SearchMode::NormalWorld,
            scene_features: images
                .iter()
                .map(|image| {
                    let mut features: SceneFeatures =
                        serde_json::from_value(image["sceneFeatures"].clone()).unwrap();
                    features.neural_valid = image["neuralValid"]
                        .as_u64()
                        .map(|count| u8::try_from(count).unwrap());
                    features
                })
                .collect(),
            global_tile_quota: None,
            fallback_skyline_weight: None,
            pre_rerank_compactness_weight: Some(0.5),
            pre_rerank_compactness_mode: Some(global::CompactnessMode::ProximityPresence),
            dimension: Dimension::Overworld,
            structures: vec![],
            structure_anchor: None,
            candidate_seeds: vec![],
            candidate_dimensions: vec![],
            min_radius: None,
            max_radius: None,
            cache_tiles: false,
            top_k: 60,
            debug_mode: true,
        };
        let seed = parse_seed(&request_template.seed).unwrap();
        let version = parse_version(&request_template.version).unwrap();
        let mut tile_candidates = Vec::<Vec<global::Entry>>::with_capacity(90);
        let mut baseline_pool = Vec::new();
        let mut target_proposal_components = None;
        let scan_started = Instant::now();
        for index in 0..90 {
            let ring = (index as f64).sqrt().floor() as i32;
            let offset = index - ring * ring;
            let (tile_x, tile_z) = if offset <= ring {
                (ring, offset)
            } else {
                (2 * ring - offset, ring)
            };
            let center = Point {
                x: tile_x * 16_384 + 8192,
                z: tile_z * 16_384 + 8192,
            };
            let mut request = request_template.clone();
            request.center_x = center.x;
            request.center_z = center.z;
            request.global_pool = Some(std::mem::take(&mut baseline_pool));
            let mut trace = global::RunTrace {
                target,
                tolerance: fields["tolerance_blocks"].parse().unwrap(),
                proposals: Vec::new(),
                entries: Vec::new(),
                score_components: Vec::new(),
            };
            let result = global::run_with_trace(
                &request,
                seed,
                version,
                Point {
                    x: center.x - request.radius,
                    z: center.z - request.radius,
                },
                &mut trace,
            )
            .unwrap();
            if index == 0 {
                target_proposal_components = trace
                    .score_components
                    .iter()
                    .find(|score| {
                        score.entry.x == target_proposal.x && score.entry.z == target_proposal.z
                    })
                    .copied();
            }
            baseline_pool = result.global_pool.unwrap_or_default();
            tile_candidates.push(trace.entries);
        }
        let baseline_scan_ms = scan_started.elapsed().as_secs_f64() * 1000.;
        let target_proposal_entry = tile_candidates[0]
            .iter()
            .find(|entry| entry.x == target_proposal.x && entry.z == target_proposal.z)
            .copied()
            .expect("target-area proposal should be scored in tile (0,0)");
        let nearby_shortlist = baseline_pool
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let dx = i64::from(entry.x) - i64::from(target.x);
                let dz = i64::from(entry.z) - i64::from(target.z);
                (dx * dx + dz * dz <= 250_i64 * 250_i64).then_some(serde_json::json!({
                    "rank": index + 1,
                    "position": {"x": entry.x, "z": entry.z},
                    "distanceFromApproxTarget": (dx as f64).hypot(dz as f64),
                    "score": entry.quality as f64 / 1_000_000.,
                }))
            })
            .collect::<Vec<_>>();

        let mut pool_scenarios = Vec::new();
        let mut baseline_pool_merge_ms = 0.;
        let mut selected_quota = None::<usize>;
        for quota in [None, Some(4), Some(8), Some(16), Some(32), Some(60)] {
            let started = Instant::now();
            let mut pool = Vec::new();
            for entries in &tile_candidates {
                pool = global::merge_tile_candidates(&pool, entries, quota);
            }
            let merge_ms = started.elapsed().as_secs_f64() * 1000.;
            if quota.is_none() {
                baseline_pool_merge_ms = merge_ms;
            }
            let target_rank = pool
                .iter()
                .position(|entry| entry.x == target_proposal.x && entry.z == target_proposal.z)
                .map(|index| index + 1);
            let target_tile_present = pool
                .iter()
                .any(|entry| (0..16_384).contains(&entry.x) && (0..16_384).contains(&entry.z));
            let tile_entries = &tile_candidates[0];
            let target_tile_local_rank = {
                let mut ranked = tile_entries.clone();
                ranked.sort_unstable_by(|a, b| b.cmp(a));
                ranked
                    .iter()
                    .position(|entry| entry.x == target_proposal.x && entry.z == target_proposal.z)
                    .map(|index| index + 1)
            };
            if selected_quota.is_none() && target_rank.is_some() {
                selected_quota = quota;
            }
            pool_scenarios.push(serde_json::json!({
                "perTileQuota": quota,
                "poolSize": pool.len(),
                "targetProposal": target_proposal,
                "targetProposalLocalRankInTile0": target_tile_local_rank,
                "targetProposalGlobalShortlistRank": target_rank,
                "targetProposalInTop60": target_rank.is_some(),
                "targetTile00RepresentedInTop60": target_tile_present,
                "cutoffScore": pool.last().map(|entry| entry.quality as f64 / 1_000_000.),
                "poolMergeMs": merge_ms,
                "estimatedTotalScanMs": baseline_scan_ms + merge_ms - baseline_pool_merge_ms,
                "estimatedRuntimeDeltaMs": merge_ms - baseline_pool_merge_ms,
            }));
        }

        let baseline_shortlist = global::merge_tile_candidates(
            &[],
            &tile_candidates
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>(),
            None,
        );
        let mut fallback_target_scores = Vec::new();
        for weight in [1.0, 0.5, 0.1, 0.0] {
            let mut request = request_template.clone();
            request.verify_pool = true;
            request.fallback_skyline_weight = Some(weight);
            request.global_pool = Some(vec![target_proposal_entry]);
            let candidate = global::run(&request, seed, version, Point { x: 0, z: 0 })
                .unwrap()
                .candidates
                .into_iter()
                .next()
                .unwrap();
            let signals = candidate.signals.as_ref().unwrap();
            fallback_target_scores.push(serde_json::json!({
                "fallbackSkylineWeight": weight,
                "targetPosition": candidate.position,
                "preRerankScore": target_proposal_entry.quality as f64 / 1_000_000.,
                "totalScore": signals.total_score,
                "skylineScore": signals.skyline,
                "fallbackFrameSkylineConfidence": global::skyline_confidence(&request, 3),
            }));
        }

        let mut reranked = Vec::new();
        for weight in [0.5] {
            let mut request = request_template.clone();
            request.verify_pool = true;
            request.fallback_skyline_weight = Some(weight);
            request.global_pool = Some(baseline_shortlist.clone());
            let started = Instant::now();
            let result = global::run(&request, seed, version, Point { x: 0, z: 0 }).unwrap();
            let verify_ms = started.elapsed().as_secs_f64() * 1000.;
            reranked.push(serde_json::json!({
                "fallbackSkylineWeight": weight,
                "verifyMs": verify_ms,
                "top10": result.candidates.iter().take(10).map(|candidate| serde_json::json!({
                    "position": candidate.position,
                    "rankScore": candidate.rank_score,
                    "distanceFromApproxTarget": f64::from(candidate.position.x - target.x)
                        .hypot(f64::from(candidate.position.z - target.z)),
                    "skylineScore": candidate.signals.as_ref().map(|signals| signals.skyline),
                    "totalScore": candidate.signals.as_ref().map(|signals| signals.total_score),
                })).collect::<Vec<_>>(),
            }));
        }

        let artifact = serde_json::json!({
            "fixture": "tests_ss 4-frame replay, 90 tiles, ++ quadrant",
            "preRerankCompactnessMode": "proximity_presence",
            "preRerankCompactnessWeight": 0.5,
            "approximateTarget": target,
            "targetProposal": target_proposal,
            "targetProposalScore": target_proposal_entry.quality as f64 / 1_000_000.,
            "targetProposalScoreComponents": target_proposal_components.map(|score| serde_json::json!({
                "proximityPresence": score.biome_fit,
                "sceneMatch": score.scene_match,
                "structureScore": score.structure_score,
                "modePrior": score.mode_prior,
            })),
            "targetProposalShortlistRank": baseline_pool
                .iter()
                .position(|entry| entry.x == target_proposal.x && entry.z == target_proposal.z)
                .map(|index| index + 1),
            "top60CutoffScore": baseline_pool.last().map(|entry| entry.quality as f64 / 1_000_000.),
            "nearbyCandidatesWithin250InTop60": nearby_shortlist,
            "targetTile": {"tileX": 0, "tileZ": 0, "tileIndex": 0},
            "neuralValidColumns": images.iter().map(|image| image["neuralValid"].clone()).collect::<Vec<_>>(),
            "baselineScanMs": baseline_scan_ms,
            "baselinePoolMergeMs": baseline_pool_merge_ms,
            "poolScenarios": pool_scenarios,
            "fallbackWeightAffectsPreRerankShortlist": false,
            "fallbackWeightDoesNotChangeShortlistCutoff": true,
            "fallbackTargetScores": fallback_target_scores,
            "baselineAndDownweightedRerank": reranked,
            "runtimeMethod": "One real 90-tile baseline scan; quota variants replay the captured per-tile scored proposals through the same production pool merger. Estimated total scan time replaces only measured pool-merge time; landscape generation and scoring are unchanged by quota.",
            "selectedQuotaContainingTarget": selected_quota,
        });
        let destination = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/global_quota_experiment.json");
        std::fs::write(destination, serde_json::to_vec_pretty(&artifact).unwrap()).unwrap();
        eprintln!(
            "GLOBAL QUOTA EXPERIMENT: {}",
            serde_json::to_string_pretty(&artifact).unwrap()
        );
    }
}
