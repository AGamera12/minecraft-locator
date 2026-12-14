use super::*;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

unsafe extern "C" {
    fn locator_landscape_rows(
        seed: u64,
        version: i32,
        dimension: i32,
        x: i32,
        z: i32,
        stride: i32,
        width: i32,
        rows: i32,
        ids: *mut i32,
        heights: *mut f32,
    ) -> i32;
}

type LandscapeKey = (i64, i32, i32, i32, i32, i32, i32);

#[derive(Clone)]
struct CachedLandscape {
    key: LandscapeKey,
    biomes: Arc<Vec<i32>>,
    heights: Arc<Vec<f32>>,
}

static LANDSCAPE_CACHE: OnceLock<Mutex<VecDeque<CachedLandscape>>> = OnceLock::new();
const LANDSCAPE_CACHE_TILES: usize = 8;

fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 8))
}

pub(super) fn landscape(
    seed: i64,
    version: i32,
    dimension: Dimension,
    origin: Point,
    step: i32,
    side: i32,
    use_cache: bool,
) -> Result<(Arc<Vec<i32>>, Arc<Vec<f32>>), String> {
    let key = (
        seed,
        version,
        dimension.cubiomes(),
        origin.x,
        origin.z,
        step,
        side,
    );
    if use_cache {
        let mut entries = LANDSCAPE_CACHE
            .get_or_init(|| Mutex::new(VecDeque::new()))
            .lock()
            .map_err(|_| "Landscape cache lock failed")?;
        if let Some(index) = entries.iter().position(|entry| entry.key == key) {
            let entry = entries
                .remove(index)
                .ok_or("Landscape cache entry disappeared")?;
            let result = (Arc::clone(&entry.biomes), Arc::clone(&entry.heights));
            entries.push_front(entry);
            return Ok(result);
        }
    }
    let n = side as usize;
    let mut ids = vec![0; n * n];
    let mut heights = vec![0.; n * n];
    let rows = n.div_ceil(workers());
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for (i, (a, b)) in ids
            .chunks_mut(rows * n)
            .zip(heights.chunks_mut(rows * n))
            .enumerate()
        {
            jobs.push(scope.spawn(move || {
                // Both exclusive slices have exactly width * row_count elements.
                unsafe {
                    locator_landscape_rows(
                        seed as u64,
                        version,
                        dimension.cubiomes(),
                        origin.x,
                        origin.z + (i * rows) as i32 * step,
                        step,
                        side,
                        (a.len() / n) as i32,
                        a.as_mut_ptr(),
                        b.as_mut_ptr(),
                    )
                }
            }));
        }
        for job in jobs {
            if job.join().map_err(|_| "Climate worker stopped")? != 0 {
                return Err("Climate sampling failed".to_string());
            }
        }
        check_cancel()
    })?;
    let biomes = Arc::new(ids);
    let heights = Arc::new(heights);
    if use_cache {
        let mut entries = LANDSCAPE_CACHE
            .get_or_init(|| Mutex::new(VecDeque::new()))
            .lock()
            .map_err(|_| "Landscape cache lock failed")?;
        entries.retain(|entry| entry.key != key);
        entries.push_front(CachedLandscape {
            key,
            biomes: Arc::clone(&biomes),
            heights: Arc::clone(&heights),
        });
        entries.truncate(LANDSCAPE_CACHE_TILES);
    }
    Ok((biomes, heights))
}

type Fit = (f32, Vec<pose::Pose>, Vec<Vec<Option<f32>>>);
pub(super) struct Evaluation {
    pub relief: f32,
    pub fit: Option<Fit>,
    pub heights: Option<Vec<f32>>,
}

// Keep each engine's mutable horizon cache private and return results in input
// order so scheduling never affects rank or tie-breaking.
pub(super) fn evaluate(
    req: &SearchRequest,
    seed: i64,
    version: i32,
    points: &[Point],
    step: i32,
) -> Result<Vec<Evaluation>, String> {
    let side = 2 * pose::R / step + 1;
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for chunk in points.chunks(points.len().div_ceil(workers()).max(1)) {
            jobs.push(scope.spawn(move || {
                let mut engine = pose::Engine::new(req, step);
                let mut h = vec![0.; (side * side) as usize];
                let mut results = Vec::with_capacity(chunk.len());
                for p in chunk {
                    check_cancel()?;
                    if unsafe {
                        locator_sample_relief(
                            seed as u64,
                            version,
                            req.dimension.cubiomes(),
                            p.x,
                            p.z,
                            side,
                            step,
                            h.as_mut_ptr(),
                        )
                    } != 0
                    {
                        return Err("Terrain sampling failed".to_string());
                    }
                    let center = Point {
                        x: p.x.div_euclid(4) * 4,
                        z: p.z.div_euclid(4) * 4,
                    };
                    let fit = engine.search(&h, center, req);
                    let relief = if step == 16 {
                        h.sort_by(f32::total_cmp);
                        ((h[2160] - h[240]) / 95.).clamp(0., 1.)
                    } else {
                        0.
                    };
                    results.push(Evaluation {
                        relief,
                        fit,
                        heights: (step == 4).then(|| h.clone()),
                    });
                }
                Ok(results)
            }));
        }
        let mut results = Vec::with_capacity(points.len());
        for job in jobs {
            results.extend(job.join().map_err(|_| "Terrain worker stopped")??);
        }
        Ok(results)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fused_grid_matches_separate_samplers() {
        for version in [12006, 12103, 12111] {
            let start = Point { x: -497, z: 77 };
            let (ids, h) =
                landscape(123, version, Dimension::Overworld, start, 64, 17, false).unwrap();
            assert_eq!(
                ids.as_ref(),
                sample_biomes(123, version, Dimension::Overworld, start, 64, 17)
                    .unwrap()
                    .as_slice()
            );
            let mut reference = vec![0.; 289];
            assert_eq!(
                unsafe {
                    locator_sample_relief(
                        123,
                        version,
                        Dimension::Overworld.cubiomes(),
                        start.x + 512,
                        start.z + 512,
                        17,
                        64,
                        reference.as_mut_ptr(),
                    )
                },
                0
            );
            assert_eq!(h.as_ref(), &reference);
        }
    }

    #[test]
    fn optional_landscape_cache_reuses_sampled_tiles() {
        let origin = Point { x: -128, z: 256 };
        let first =
            landscape(987654321, 12103, Dimension::Overworld, origin, 64, 17, true).unwrap();
        let second =
            landscape(987654321, 12103, Dimension::Overworld, origin, 64, 17, true).unwrap();
        assert!(Arc::ptr_eq(&first.0, &second.0));
        assert!(Arc::ptr_eq(&first.1, &second.1));
    }
}
