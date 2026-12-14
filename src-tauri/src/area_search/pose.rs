// North-zero clockwise panorama. Camera pitch is positive down.
use super::{Point, SearchRequest, distance_sq, quadrant};
use std::collections::HashMap;
use std::f32::consts::TAU;
const BINS: usize = 180;
pub(super) const R: i32 = 384;
const CAP: f32 = 8.0 * TAU / 360.0;
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Pose {
    pub x: i32,
    pub z: i32,
    pub yaw: i32,
    pub pitch: i32,
    pub eye: f32,
    pub error: f32,
}
impl Pose {
    pub fn point(self) -> Point {
        Point {
            x: self.x,
            z: self.z,
        }
    }
}
struct Ray {
    bin: usize,
    elevation: f32,
    column: usize,
    x: f32,
    y: f32,
}
struct Projection {
    pitch: i32,
    rays: Vec<Ray>,
}
type View = Vec<Projection>;
pub(super) struct Engine {
    views: Vec<View>,
    source_indices: Vec<usize>,
    offsets: Vec<Vec<(isize, f32, f32)>>,
    cache: HashMap<(i32, i32), Vec<Pose>>,
    step: i32,
}
impl Engine {
    pub fn new(req: &SearchRequest, step: i32) -> Self {
        let f = (req.fov.to_radians() / 2.).tan();
        let view_sources: Vec<_> = req
            .photo_profiles
            .iter()
            .enumerate()
            .filter(|(_, v)| v.iter().flatten().count() >= 16)
            .map(|(i, v)| {
                let aspect = req.aspects.get(i).copied().unwrap_or(160. / 84.);
                let view = (-36i32..=36)
                    .step_by(2)
                    .map(|pitch| {
                        let (s, c) = (pitch as f32).to_radians().sin_cos();
                        let rays = v
                            .iter()
                            .enumerate()
                            .filter_map(|(column, a)| {
                                let y = a.as_ref()?.tan();
                                let x = ((column as f32 + 0.5) / 12. - 1.) * aspect * f;
                                let forward = c + y * s;
                                let az = x.atan2(forward);
                                let elevation = (y * c - s).atan2(x.hypot(forward));
                                let bin = ((az / TAU * BINS as f32).round() as i32)
                                    .rem_euclid(BINS as i32)
                                    as usize;
                                Some(Ray {
                                    bin,
                                    elevation,
                                    column,
                                    x,
                                    y,
                                })
                            })
                            .collect();
                        Projection { pitch, rays }
                    })
                    .collect();
                (i, view)
            })
            .collect();
        let source_indices = view_sources.iter().map(|(i, _)| *i).collect();
        let views = view_sources.into_iter().map(|(_, view)| view).collect();
        let side = 2 * R / step + 1;
        let offsets = (0..BINS)
            .map(|i| {
                let (dx, dz) = (TAU * i as f32 / BINS as f32).sin_cos();
                let mut offsets = Vec::new();
                for d in 2..192 {
                    let x = (dx * d as f32 / step as f32).floor() as i32;
                    let z = (-dz * d as f32 / step as f32).floor() as i32;
                    let off = (z * side + x) as isize;
                    if offsets.last().is_none_or(|&(old, _, _)| old != off) {
                        offsets.push((off, 1. / d as f32, 1. / d as f32));
                    } else if let Some(last) = offsets.last_mut() {
                        last.2 = 1. / d as f32;
                    }
                }
                offsets
            })
            .collect();
        Self {
            views,
            source_indices,
            offsets,
            cache: HashMap::new(),
            step,
        }
    }
    pub fn usable(&self) -> bool {
        !self.views.is_empty()
    }
    pub fn source_index(&self, view: usize) -> usize {
        self.source_indices[view]
    }
    fn horizon(&self, h: &[f32], p: Point, center: Point, eye: f32) -> [f32; 2 * BINS] {
        let index = ((R + p.z - center.z) / self.step * (2 * R / self.step + 1)
            + (R + p.x - center.x) / self.step) as isize;
        let y = h[index as usize] + eye;
        let mut hor = [0.; 2 * BINS];
        for (i, ray) in self.offsets.iter().enumerate() {
            let mut rise = f32::NEG_INFINITY;
            // Both endpoints of each intersected cell matter below the camera.
            for &(off, near, far) in ray {
                let height = h[(index + off) as usize] - y;
                rise = rise.max(height * if height < 0. { far } else { near });
            }
            hor[i] = rise.atan();
            hor[i + BINS] = hor[i];
        }
        hor
    }
    fn evaluate(&self, h: &[f32], p: Point, center: Point, fine: bool) -> Vec<Pose> {
        let mut best = vec![
            Pose {
                x: p.x,
                z: p.z,
                yaw: 0,
                pitch: 0,
                eye: 0.,
                error: f32::INFINITY
            };
            self.views.len()
        ];
        for eye in [1.62, 8.] {
            let hor = self.horizon(h, p, center, eye);
            for (v, b) in self.views.iter().zip(&mut best) {
                // Six-degree quick pitch spacing includes level and both endpoints.
                let pitch_stride = if fine {
                    1
                } else if self.step == 16 {
                    3
                } else {
                    2
                };
                for projection in v.iter().step_by(pitch_stride) {
                    let n = projection.rays.len() as f32;
                    'yaw: for yaw in (0..BINS).step_by(if fine {
                        1
                    } else if self.step == 16 {
                        4
                    } else {
                        2
                    }) {
                        let mut cost = 0.;
                        for r in &projection.rays {
                            cost += (hor[yaw + r.bin] - r.elevation).abs().min(CAP);
                            if cost >= b.error * n {
                                continue 'yaw;
                            }
                        }
                        if cost / n < b.error {
                            *b = Pose {
                                x: p.x,
                                z: p.z,
                                yaw: yaw as i32 * 2 - 180,
                                pitch: projection.pitch,
                                eye,
                                error: cost / n,
                            };
                        }
                    }
                }
            }
        }
        best
    }
    pub fn search(
        &mut self,
        h: &[f32],
        center: Point,
        req: &SearchRequest,
    ) -> Option<(f32, Vec<Pose>, Vec<Vec<Option<f32>>>)> {
        if !self.usable() {
            return None;
        }
        let allowed = |p: Point| {
            req.quadrants & quadrant(p) != 0
                && (p.x - req.center_x).abs() <= req.radius
                && (p.z - req.center_z).abs() <= req.radius
        };
        let mut scores = vec![Vec::<Pose>::new(); self.views.len()];
        let extent = if self.step == 16 { 160 } else { 176 };
        let increment = if self.step == 16 { 32 } else { 16 };
        for z in (-extent..=extent).step_by(increment) {
            for x in (-extent..=extent).step_by(increment) {
                let p = Point {
                    x: center.x + x,
                    z: center.z + z,
                };
                if !allowed(p) {
                    continue;
                }
                let key = (p.x, p.z);
                if !self.cache.contains_key(&key) {
                    let vals = self.evaluate(h, p, center, false);
                    self.cache.insert(key, vals);
                }
                for (row, &pose) in scores.iter_mut().zip(&self.cache[&key]) {
                    row.push(pose);
                }
            }
        }
        if scores.iter().any(Vec::is_empty) {
            return None;
        }
        // Refine separate local minima rather than many neighbors on one ridge.
        let mut points = std::collections::BTreeSet::new();
        if self.step == 4 {
            for row in &mut scores {
                row.sort_by(|a, b| a.error.total_cmp(&b.error));
                let mut kept = Vec::new();
                for pose in row.iter() {
                    if kept.iter().any(|&p| distance_sq(p, pose.point()) < 32 * 32) {
                        continue;
                    }
                    kept.push(pose.point());
                    for dz in (-8..=8).step_by(self.step as usize) {
                        for dx in (-8..=8).step_by(self.step as usize) {
                            let p = Point {
                                x: pose.x + dx,
                                z: pose.z + dz,
                            };
                            if allowed(p) {
                                points.insert((p.x, p.z));
                            }
                        }
                    }
                    if kept.len() == 4 {
                        break;
                    }
                }
            }
        }
        for (x, z) in points {
            for (row, pose) in scores
                .iter_mut()
                .zip(self.evaluate(h, Point { x, z }, center, true))
            {
                row.push(pose);
            }
        }
        let mut best = scores
            .iter()
            .map(|row| {
                *row.iter()
                    .min_by(|a, b| a.error.total_cmp(&b.error))
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let mut penalty = 0.;
        if let Some(distance) = req.separation.filter(|_| best.len() == 2) {
            let mut min = f32::INFINITY;
            for a in &scores[0] {
                for b in &scores[1] {
                    let gap = (distance_sq(a.point(), b.point()) as f32).sqrt();
                    let extra = ((gap - distance).abs() / 64.).min(1.) * 2f32.to_radians();
                    let cost = (a.error + b.error) * 0.4 + a.error.max(b.error) * 0.2 + extra;
                    if cost < min {
                        min = cost;
                        best[0] = *a;
                        best[1] = *b;
                        penalty = extra;
                    }
                }
            }
        }
        let mut previews = Vec::new();
        for (v, b) in self.views.iter().zip(&best) {
            let hor = self.horizon(h, b.point(), center, b.eye);
            let projection = &v[((b.pitch + 36) / 2) as usize];
            let mut preview = vec![None; 24];
            let (s, c) = (b.pitch as f32).to_radians().sin_cos();
            for r in &projection.rays {
                let e = hor[((b.yaw + 180) / 2) as usize + r.bin];
                let up = e.tan() * r.x.hypot(c + r.y * s);
                let forward = c + r.y * s;
                preview[r.column] = Some((up * c + forward * s).atan2(forward * c - up * s));
            }
            previews.push(preview);
        }
        let mean = best.iter().map(|b| b.error).sum::<f32>() / best.len() as f32;
        let worst = best.iter().map(|b| b.error).fold(0., f32::max);
        Some((0.8 * mean + 0.2 * worst + penalty, best, previews))
    }
}

impl Engine {
    // Global finalists use a smaller camera box and retain multiple minima
    // per frame until the cross-view optimization has finished.
    pub(super) fn hypotheses(
        &self,
        h: &[f32],
        center: Point,
        req: &SearchRequest,
    ) -> Vec<Vec<Pose>> {
        let mut rows = vec![Vec::new(); self.views.len()];
        let allowed = |p: Point| {
            req.quadrants & quadrant(p) != 0
                && (-29_999_984..29_999_984).contains(&p.x)
                && (-29_999_984..29_999_984).contains(&p.z)
        };
        for dz in (-64..=64).step_by(16) {
            for dx in (-64..=64).step_by(16) {
                let p = Point {
                    x: center.x + dx,
                    z: center.z + dz,
                };
                if allowed(p) {
                    for (row, pose) in rows.iter_mut().zip(self.evaluate(h, p, center, false)) {
                        row.push(pose);
                    }
                }
            }
        }
        let mut refine = std::collections::BTreeSet::new();
        for row in &mut rows {
            row.sort_by(|a, b| a.error.total_cmp(&b.error));
            let mut seeds = Vec::new();
            for pose in row.iter() {
                if seeds
                    .iter()
                    .any(|&p| distance_sq(p, pose.point()) < 24 * 24)
                {
                    continue;
                }
                seeds.push(pose.point());
                for dx in [-8, 0, 8] {
                    for dz in [-8, 0, 8] {
                        let p = Point {
                            x: pose.x + dx,
                            z: pose.z + dz,
                        };
                        if (p.x - center.x).abs() <= 64
                            && (p.z - center.z).abs() <= 64
                            && allowed(p)
                        {
                            refine.insert((p.x, p.z));
                        }
                    }
                }
                if seeds.len() == 3 {
                    break;
                }
            }
        }
        for (x, z) in refine {
            for (row, pose) in rows
                .iter_mut()
                .zip(self.evaluate(h, Point { x, z }, center, true))
            {
                row.push(pose);
            }
        }
        rows
    }

    pub(super) fn curve(
        &self,
        h: &[f32],
        center: Point,
        index: usize,
        p: Pose,
    ) -> Vec<Option<f32>> {
        let hor = self.horizon(h, p.point(), center, p.eye);
        let projection = &self.views[index][((p.pitch + 36) / 2) as usize];
        let (s, c) = (p.pitch as f32).to_radians().sin_cos();
        let mut values = vec![None; 24];
        for r in &projection.rays {
            let e = hor[((p.yaw + 180) / 2) as usize + r.bin];
            let forward = c + r.y * s;
            let up = e.tan() * r.x.hypot(forward);
            values[r.column] = Some((up * c + forward * s).atan2(forward * c - up * s));
        }
        values
    }
}
