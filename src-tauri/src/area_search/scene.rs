use super::*;
pub(super) fn proposals(
    tested: &mut u64,
    req: &SearchRequest,
    grid: &[i32],
    heights: &[f32],
    side: i32,
    start: Point,
    step: i32,
) -> Result<Vec<(Point, Option<Point>, i32)>, String> {
    let mut cues = [0f32; 6];
    for view in &req.features {
        for (v, &obs) in cues.iter_mut().zip(view) {
            *v = v.max(obs);
        }
    }
    // Normalize against the strongest possible evidence, never against a
    // tile's local winner. Unmentioned features carry zero weight.
    let max_score = 3. * cues[0]
        + 2. * cues[1]
        + cues[2]
        + cues[3]
        + 2. * cues[4]
        + 1.25 * cues[5]
        + 0.4
        + req
            .clues
            .iter()
            .map(|(_, w)| (*w).max(0) as f32)
            .sum::<f32>();
    let mut out = vec![];
    let radius = req.biome_radius.unwrap_or(192) / step;
    let margin = (side - 1) / 2 - req.radius / step;
    let filter = req
        .biome_radius
        .map(|r| biome_filter::Filter::new(&req.clues, r, step, side));
    for j in (margin..side - margin).step_by((64 / step).max(1) as usize) {
        check_cancel()?;
        for i in (margin..side - margin).step_by((64 / step).max(1) as usize) {
            let p = grid_point(start, i, j, step);
            if quadrant(p) & req.quadrants == 0
                || (p.x - req.center_x).abs() > req.radius
                || (p.z - req.center_z).abs() > req.radius
            {
                continue;
            }
            *tested += 1;
            if filter
                .as_ref()
                .is_some_and(|f| !f.accepts(grid, (j * side + i) as usize))
            {
                continue;
            }
            let mut counts = [0f32; 7];
            let mut borders = 0.;
            let mut high = 0f32;
            let mut low = 320f32;
            let mut seen = [false; 256];
            for z in j - radius..=j + radius {
                for x in i - radius..=i + radius {
                    let k = (z * side + x) as usize;
                    let id = grid[k];
                    if (0..256).contains(&id) {
                        seen[id as usize] = true;
                    }
                    if x > i - radius && id != grid[k - 1] {
                        borders += 1.;
                    }
                    high = high.max(heights[k]);
                    low = low.min(heights[k].max(62.));
                    let group = match id {
                        6 | 184 => 0,
                        5 | 30 | 32 | 33 | 160 => 1,
                        4 | 27 | 29 | 132 | 155 => 2,
                        12 | 11 | 26 | 178..=181 => 3,
                        3 | 34 | 131 | 162 | 177..=182 => 4,
                        0 | 10 | 24 | 44..=50 => 5,
                        7 => 6,
                        _ => continue,
                    };
                    counts[group] += 1.;
                }
            }
            let n = ((radius * 2 + 1).pow(2)) as f32;
            let strength = |i: usize, share: f32| (counts[i] / (n * share)).min(1.).sqrt();
            let mut score = 3. * cues[0] * strength(0, 0.22)
                + 2. * cues[1] * strength(1, 0.18)
                + cues[2] * strength(2, 0.12)
                + cues[3] * strength(3, 0.06)
                + cues[4] * (strength(4, 0.1) + ((high - low) / 65.).clamp(0., 1.))
                + cues[5] * (strength(5, 0.13) + 0.25 * strength(6, 0.05))
                + 0.4 * (borders / n * 4.).min(1.);
            for &(id, w) in &req.clues {
                if filter.is_some() && matches!(w, 3 | 5 | -5) {
                    score += w.max(0) as f32;
                } else if seen.get(id as usize) == Some(&true) {
                    score += w as f32;
                }
            }
            out.push((
                p,
                None,
                (10000. * (max_score - score).max(0.) / max_score) as i32,
            ));
        }
    }
    out.sort_by_key(|r| r.2);
    Ok(out)
}
pub(super) fn joint(poses: &[pose::Pose]) -> f32 {
    if poses.len() < 2 {
        return 0.;
    }
    let mut sum = 0.;
    let mut n = 0.;
    for (i, a) in poses.iter().enumerate() {
        for b in &poses[..i] {
            let gap = (distance_sq(a.point(), b.point()) as f32).sqrt();
            sum += ((gap - 128.) / 200.).clamp(0., 1.);
            n += 1.;
        }
    }
    sum / n * 0.008
}

// Compare the predicted near and far biome sectors to each view's visible palette.
// Repeated observations of one biome contribute once per view.
pub(super) fn sectors(
    req: &SearchRequest,
    poses: &[pose::Pose],
    grid: &[i32],
    side: i32,
    start: Point,
    step: i32,
) -> f32 {
    let mut cost = 0.;
    for (p, (view, v)) in poses.iter().zip(
        req.features
            .iter()
            .zip(&req.photo_profiles)
            .enumerate()
            .filter(|(_, (_, r))| r.iter().flatten().count() >= 16)
            .map(|(i, (f, _))| (i, f)),
    ) {
        let mut water = [0f32; 3];
        let mut sand = false;
        let mut hit = [0f32; 6];
        for angle in (-60..=60).step_by(15) {
            let (s, c) = ((p.yaw + angle) as f32).to_radians().sin_cos();
            for d in [32., 64., 96., 128., 160., 192.] {
                let x = ((p.x - start.x) as f32 - s * d).round() as i32;
                let z = ((p.z - start.z) as f32 + c * d).round() as i32;
                if x < 0 || z < 0 || x / step >= side || z / step >= side {
                    continue;
                }
                let id = grid[(z / step * side + x / step) as usize];
                sand |= matches!(id, 2 | 16 | 26);
                if matches!(id, 0 | 6 | 7 | 10 | 11 | 24 | 44..=50 | 184) {
                    water[((angle + 60) / 45) as usize] += 1.;
                }
                let i = match id {
                    6 | 184 => 0,
                    5 | 30 | 32 | 33 | 160 => 1,
                    4 | 27 | 29 | 132 | 155 => 2,
                    12 | 11 | 26 | 178..=181 => 3,
                    3 | 34 | 131 | 162 | 177 | 182 => 4,
                    0 | 7 | 10 | 24 | 44..=50 => 5,
                    _ => continue,
                };
                hit[i] += 1.;
            }
        }
        // Only positive evidence: an obscured shoreline conveys no absence.
        if let Some(surface) = req.surfaces.get(view) {
            for i in 0..3 {
                cost += 0.35 * surface[i] * (1. - (water[i] / 4.).min(1.));
            }
            if !sand {
                cost += 0.25 * surface[3];
            }
        }
        for i in 0..6 {
            cost += v[i] * (1. - (hit[i] / 5.).min(1.));
        }
    }
    cost * 0.004 / poses.len().max(1) as f32
}
