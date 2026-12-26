//! Reads a QR code (ISO/IEC 18004) out of a grey picture: any version and
//! level, turned, tilted or mirrored, dark on light or, as on a dark screen,
//! light on dark. What a code holds comes from
//! whoever printed it, so nothing here trusts a length or a count in it.

/// Codewords of error correction in each block, by level (L, M, Q, H) and
/// version.
const CORRECTION: [[u8; 40]; 4] = [
    [
        7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];
/// Blocks, by level and version.
const BLOCKS: [[u8; 40]; 4] = [
    [
        1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19,
        19, 20, 21, 22, 24, 25,
    ],
    [
        1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31,
        33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40,
        43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48,
        51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];
/// The level's place in the tables above, by its two bits in a code.
const LEVELS: [usize; 4] = [1, 0, 3, 2];

/// A cell is dark when it is this much darker than what is around it.
const DARKER: u64 = 88;
/// Finder patterns looked at, and arrangements of three tried.
const FINDERS: usize = 12;
const TRIES: usize = 8;

/// What the code in a grey picture of `width` x `height` says, if one is
/// there and whole.
pub fn read(grey: &[u8], width: usize, height: usize) -> Option<String> {
    if width < 21 || height < 21 || grey.len() != width.checked_mul(height)? {
        return None;
    }
    // A wide neighbourhood takes a large code, a narrow one uneven light.
    let side = width.min(height);
    let ways = [(side / 3, false), (side / 10, false), (side / 3, true), (side / 10, true)];
    ways.into_iter().find_map(|(around, inverted)| {
        let picture = Picture::of(grey, width, height, around.max(8), inverted);
        let finders = picture.finders();
        corners(&finders)
            .into_iter()
            .take(TRIES)
            .find_map(|corners| picture.code(corners))
    })
}

type Point = (f32, f32);

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The picture in black and white.
struct Picture {
    dark: Vec<bool>,
    width: usize,
    height: usize,
}

/// The centre of a finder pattern, and about how large its modules are.
#[derive(Clone, Copy)]
struct Finder {
    at: Point,
    module: f32,
    seen: u32,
}

impl Picture {
    /// Each cell against the mean of the `around` cells about it. In an
    /// `inverted` one the light cells count as dark.
    fn of(grey: &[u8], width: usize, height: usize, around: usize, inverted: bool) -> Self {
        // Sums of everything above and left.
        let row = width + 1;
        let mut sums = vec![0u32; row * (height + 1)];
        for y in 0..height {
            let mut line = 0;
            for x in 0..width {
                line += u32::from(grey[y * width + x]);
                sums[(y + 1) * row + x + 1] = sums[y * row + x + 1].wrapping_add(line);
            }
        }
        let half = around / 2;
        let mut dark = vec![false; width * height];
        for y in 0..height {
            let (top, bottom) = (y.saturating_sub(half), (y + half + 1).min(height));
            for x in 0..width {
                let (left, right) = (x.saturating_sub(half), (x + half + 1).min(width));
                let sum = sums[bottom * row + right]
                    .wrapping_sub(sums[top * row + right])
                    .wrapping_sub(sums[bottom * row + left])
                    .wrapping_add(sums[top * row + left]);
                let cells = ((bottom - top) * (right - left)) as u64;
                let (cell, mean) = (u64::from(grey[y * width + x]) * cells * 100, u64::from(sum));
                dark[y * width + x] = if inverted {
                    cell > mean * (200 - DARKER)
                } else {
                    cell < mean * DARKER
                };
            }
        }
        Self { dark, width, height }
    }

    /// Light outside the picture.
    fn dark(&self, (x, y): Point) -> bool {
        x >= 0.0
            && y >= 0.0
            && (x as usize) < self.width
            && (y as usize) < self.height
            && self.dark[y as usize * self.width + x as usize]
    }

    /// The finder patterns: dark, light, dark, light, dark as 1:1:3:1:1
    /// whichever way a line goes through the centre.
    fn finders(&self) -> Vec<Finder> {
        let mut found: Vec<Finder> = Vec::new();
        for y in (0..self.height).step_by(2) {
            let line = &self.dark[y * self.width..][..self.width];
            let mut runs = [0usize; 5];
            let mut length = 0;
            for x in 0..=self.width {
                if x < self.width && (x == 0 || line[x] == line[x - 1]) {
                    length += 1;
                    continue;
                }
                runs.rotate_left(1);
                runs[4] = length;
                length = 1;
                // The run that ended is dark, and so are the first and third.
                if !line[x - 1] || !finder_like(runs.map(|run| run as f32)) {
                    continue;
                }
                let middle = x as f32 - (runs[4] + runs[3]) as f32 - runs[2] as f32 / 2.0;
                let whole = runs.iter().sum::<usize>() as f32;
                if let Some(finder) = self.finder(middle, y as f32 + 0.5, whole) {
                    merge(&mut found, finder);
                }
            }
        }
        found.sort_by_key(|finder| std::cmp::Reverse(finder.seen));
        found.truncate(FINDERS);
        found
    }

    /// The finder about `x`, `y`, `whole` cells across there, if it is one
    /// down and across too.
    fn finder(&self, x: f32, y: f32, whole: f32) -> Option<Finder> {
        let (y, down) = self.centre((x, y), (0.0, 1.0), whole)?;
        let (x, across) = self.centre((x, y), (1.0, 0.0), whole)?;
        Some(Finder {
            at: (x, y),
            module: (down + across) / 14.0,
            seen: 1,
        })
    }

    /// The middle and the length of the finder's cut through `at` along
    /// `way`, a unit step along one axis.
    fn centre(&self, at: Point, way: Point, whole: f32) -> Option<(f32, f32)> {
        let most = whole as usize * 2;
        // From the middle out: the rest of the core, the light ring, the dark.
        let arm = |sign: f32| {
            let mut runs = [0usize; 3];
            let mut step = if sign > 0.0 { 0 } else { 1 };
            for (ix, run) in runs.iter_mut().enumerate() {
                loop {
                    let off = step as f32 * sign;
                    let next = (at.0 + way.0 * off, at.1 + way.1 * off);
                    let inside = next.0 >= 0.0
                        && next.1 >= 0.0
                        && next.0 < self.width as f32
                        && next.1 < self.height as f32;
                    if !inside || self.dark(next) != (ix != 1) {
                        break;
                    }
                    *run += 1;
                    step += 1;
                    if step > most {
                        return None;
                    }
                }
                if *run == 0 && (ix > 0 || sign > 0.0) {
                    return None;
                }
            }
            Some(runs.map(|run| run as f32))
        };
        let (before, after) = (arm(-1.0)?, arm(1.0)?);
        let core = before[0] + after[0];
        if !finder_like([before[2], before[1], core, after[1], after[2]]) {
            return None;
        }
        let length = before.iter().sum::<f32>() + after.iter().sum::<f32>();
        let here = (at.0 * way.0 + at.1 * way.1).floor();
        Some((here + (after[0] - before[0]) / 2.0, length))
    }

    /// The size of a module at finder `a` along the way to finder `b`: from
    /// where its outer ring ends to where it ends on the other side are
    /// seven.
    fn module(&self, a: Point, b: Point) -> Option<f32> {
        let length = distance(a, b);
        let reach = |sign: f32| {
            let way = ((b.0 - a.0) / length * sign, (b.1 - a.1) / length * sign);
            let mut dark = true;
            let mut changes = 0;
            for step in 1..(length * 4.0) as usize {
                let off = step as f32 / 4.0;
                if self.dark((a.0 + way.0 * off, a.1 + way.1 * off)) != dark {
                    dark = !dark;
                    changes += 1;
                    if changes == 3 {
                        return Some(off);
                    }
                }
            }
            None
        };
        Some((reach(1.0)? + reach(-1.0)?) / 7.0)
    }

    /// Reads the code whose finders are at `corners`: upper left, upper
    /// right, lower left.
    fn code(&self, corners: [Point; 3]) -> Option<String> {
        let [origin, right, lower] = corners;
        // On a tilted code the modules shrink toward the far side. How much
        // says how far each corner is, and that where the fourth one lies.
        let side = |other: Point| -> Option<(f32, f32)> {
            let (here, there) = (self.module(origin, other)?, self.module(other, origin)?);
            Some((distance(origin, other) / (here * there).sqrt(), (here / there).sqrt()))
        };
        let ((across, far), (down, deep)) = (side(right)?, side(lower)?);
        let depth = far + deep - 1.0;
        if depth < 0.2 {
            return None;
        }
        let fourth = (
            (right.0 * far + lower.0 * deep - origin.0) / depth,
            (right.1 * far + lower.1 * deep - origin.1) / depth,
        );
        let near = (((across + down) / 2.0 + 7.0 - 17.0) / 4.0).round() as i32;
        // The larger the code, the less a module's size says about it.
        let steps: &[i32] = if near < 7 { &[0, -1, 1] } else { &[0, -1, 1, -2, 2, -3, 3] };
        steps
            .iter()
            .filter_map(|step| usize::try_from(near + step).ok())
            .filter(|version| (1..=40).contains(version))
            .find_map(|version| {
                let size = version * 4 + 17;
                let edge = size as f32 - 3.5;
                let rough = Projection::of([
                    ((3.5, 3.5), origin),
                    ((edge, 3.5), right),
                    ((3.5, edge), lower),
                    ((edge, edge), fourth),
                ])?;
                let aligned = (version > 1).then(|| self.alignment(&rough, corners, size)).flatten();
                aligned
                    .and_then(|place| self.sampled(&place, size).said())
                    .or_else(|| self.sampled(&self.settled(corners, fourth, size)?, size).said())
            })
    }

    /// The code's place by its lower right alignment pattern, looked for
    /// where the `rough` place has it.
    fn alignment(&self, rough: &Projection, corners: [Point; 3], size: usize) -> Option<Projection> {
        let middle = size as f32 - 6.5;
        let fits = |u: f32, v: f32| {
            let mut fits = 0;
            for down in -2i32..=2 {
                for right in -2i32..=2 {
                    let dark = right.abs().max(down.abs()) != 1;
                    fits += u32::from(self.dark(rough.at(u + right as f32, v + down as f32)) == dark);
                }
            }
            fits
        };
        // Half a module a step; it may be further off in a larger code.
        let reach = (size as i32 / 5).clamp(8, 24);
        let mut best = (0, 0, (0.0, 0.0));
        for down in -reach..=reach {
            for right in -reach..=reach {
                let at = (middle + right as f32 / 2.0, middle + down as f32 / 2.0);
                let (fits, far) = (fits(at.0, at.1), right * right + down * down);
                if fits > best.0 || (fits == best.0 && far < best.1) {
                    best = (fits, far, at);
                }
            }
        }
        let (most, _, at) = best;
        if most < 21 {
            return None;
        }
        // The middle of where it fits as well.
        let (mut u, mut v, mut count) = (0.0, 0.0, 0.0);
        for down in -8..=8 {
            for right in -8..=8 {
                let near = (at.0 + right as f32 / 8.0, at.1 + down as f32 / 8.0);
                if fits(near.0, near.1) >= most {
                    (u, v, count) = (u + near.0, v + near.1, count + 1.0);
                }
            }
        }
        place(corners, (middle, middle), rough.at(u / count, v / count), size)
    }

    /// The code's place without an alignment pattern: the fourth corner is
    /// moved about `fourth` to where the finders and the timing patterns fit
    /// best.
    fn settled(&self, corners: [Point; 3], fourth: Point, size: usize) -> Option<Projection> {
        let edge = size as f32 - 3.5;
        let module = distance(corners[0], corners[1]) / (size as f32 - 7.0);
        let mut known = Vec::new();
        for ix in 0..size {
            let timing = ix >= 8 && ix < size - 8;
            if timing {
                known.extend([(ix, 6, ix % 2 == 0), (6, ix, ix % 2 == 0)]);
            }
        }
        for (left, top) in [(0, 0), (size - 7, 0), (0, size - 7)] {
            for y in 0..7usize {
                for x in 0..7usize {
                    known.push((left + x, top + y, x.abs_diff(3).max(y.abs_diff(3)) != 2));
                }
            }
        }
        let mut best: Option<(usize, i32, Projection)> = None;
        for down in -8i32..=8 {
            for right in -8i32..=8 {
                let at = (
                    fourth.0 + right as f32 * module / 4.0,
                    fourth.1 + down as f32 * module / 4.0,
                );
                let Some(place) = place(corners, (edge, edge), at, size) else {
                    continue;
                };
                let fits = known
                    .iter()
                    .filter(|&&(x, y, dark)| self.dark(place.at(x as f32 + 0.5, y as f32 + 0.5)) == dark)
                    .count();
                let far = right * right + down * down;
                if best.as_ref().is_none_or(|(most, nearest, _)| fits > *most || (fits == *most && far < *nearest)) {
                    best = Some((fits, far, place));
                }
            }
        }
        best.map(|(.., place)| place)
    }

    /// The modules of the code of `size` modules at `place`.
    fn sampled(&self, place: &Projection, size: usize) -> Modules {
        let mut modules = Modules::blank(size);
        for y in 0..size {
            for x in 0..size {
                let votes = [(0.5, 0.5), (0.3, 0.5), (0.7, 0.5), (0.5, 0.3), (0.5, 0.7)]
                    .into_iter()
                    .filter(|(u, v)| self.dark(place.at(x as f32 + u, y as f32 + v)))
                    .count();
                modules.dark[y * size + x] = votes > 2;
            }
        }
        modules
    }
}

/// The place of a code of `size` modules by its finders and one more point,
/// `known` in the code and `at` in the picture.
fn place([origin, right, lower]: [Point; 3], known: Point, at: Point, size: usize) -> Option<Projection> {
    let edge = size as f32 - 3.5;
    Projection::of([
        ((3.5, 3.5), origin),
        ((edge, 3.5), right),
        ((3.5, edge), lower),
        (known, at),
    ])
}

/// Whether five runs are a cut through a finder, give or take half a
/// module, as light bleeds and a pen or a tilt widens.
fn finder_like(runs: [f32; 5]) -> bool {
    let whole: f32 = runs.iter().sum();
    if whole < 7.0 {
        return false;
    }
    let module = whole / 7.0;
    let give = (module * 0.6).max(0.8);
    let near = |run: f32, modules: f32| (run - modules * module).abs() < give * modules.min(2.0);
    near(runs[0], 1.0) && near(runs[1], 1.0) && near(runs[2], 3.0) && near(runs[3], 1.0) && near(runs[4], 1.0)
}

/// Counts `finder` with the one it was seen as before, if any.
fn merge(found: &mut Vec<Finder>, finder: Finder) {
    let room = found.len() < 1000;
    let same = found.iter_mut().find(|other| {
        distance(other.at, finder.at) < finder.module.max(other.module) * 2.0
            && finder.module < other.module * 1.6
            && other.module < finder.module * 1.6
    });
    match same {
        Some(other) => {
            let (old, new) = (other.seen as f32, other.seen as f32 + 1.0);
            let mean = |a: f32, b: f32| (a * old + b) / new;
            other.at = (mean(other.at.0, finder.at.0), mean(other.at.1, finder.at.1));
            other.module = mean(other.module, finder.module);
            other.seen += 1;
        }
        None if room => found.push(finder),
        None => {}
    }
}

/// The threes of finders that may be a code's corners, as upper left, upper
/// right and lower left, the likeliest first.
fn corners(finders: &[Finder]) -> Vec<[Point; 3]> {
    let mut threes: Vec<(f32, [Point; 3])> = Vec::new();
    for (i, a) in finders.iter().enumerate() {
        for (j, b) in finders.iter().enumerate().skip(i + 1) {
            for c in finders.iter().skip(j + 1) {
                let modules = [a.module, b.module, c.module];
                let most = modules.into_iter().fold(0.0, f32::max);
                let least = modules.into_iter().fold(f32::MAX, f32::min);
                if most > least * 1.8 {
                    continue;
                }
                // The corner between the other two is across the longest side.
                let sides = [
                    (distance(b.at, c.at), [a.at, b.at, c.at]),
                    (distance(a.at, c.at), [b.at, a.at, c.at]),
                    (distance(a.at, b.at), [c.at, a.at, b.at]),
                ];
                let Some((long, [origin, mut right, mut lower])) = sides.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))
                else {
                    continue;
                };
                let (one, other) = (distance(origin, right), distance(origin, lower));
                let (short, side) = (one.min(other), one.max(other));
                let skew = (long * long / (one * one + other * other) - 1.0).abs();
                // Even the smallest code has 14 modules between two.
                if short < 9.0 * least || side > short * 2.0 || skew > 0.45 {
                    continue;
                }
                let turn = (right.0 - origin.0) * (lower.1 - origin.1) - (right.1 - origin.1) * (lower.0 - origin.0);
                if turn < 0.0 {
                    std::mem::swap(&mut right, &mut lower);
                }
                threes.push((skew + side / short + most / least, [origin, right, lower]));
            }
        }
    }
    threes.sort_by(|a, b| a.0.total_cmp(&b.0));
    threes.into_iter().map(|(_, corners)| corners).collect()
}

/// Where a point of the code is in the picture.
struct Projection([f32; 8]);

impl Projection {
    /// From four points and where each one is.
    fn of(points: [(Point, Point); 4]) -> Option<Self> {
        let mut rows = [[0.0f64; 9]; 8];
        for (ix, ((u, v), (x, y))) in points.into_iter().enumerate() {
            let (u, v, x, y) = (f64::from(u), f64::from(v), f64::from(x), f64::from(y));
            rows[ix * 2] = [u, v, 1.0, 0.0, 0.0, 0.0, -u * x, -v * x, x];
            rows[ix * 2 + 1] = [0.0, 0.0, 0.0, u, v, 1.0, -u * y, -v * y, y];
        }
        for column in 0..8 {
            let pivot = (column..8).max_by(|&a, &b| rows[a][column].abs().total_cmp(&rows[b][column].abs()))?;
            rows.swap(column, pivot);
            let lead = rows[column];
            if lead[column].abs() < 1e-9 {
                return None;
            }
            for (ix, row) in rows.iter_mut().enumerate() {
                if ix != column {
                    let factor = row[column] / lead[column];
                    for (each, lead) in row.iter_mut().zip(lead) {
                        *each -= factor * lead;
                    }
                }
            }
        }
        Some(Self(std::array::from_fn(|ix| (rows[ix][8] / rows[ix][ix]) as f32)))
    }

    fn at(&self, u: f32, v: f32) -> Point {
        let [a, b, c, d, e, f, g, h] = self.0;
        let depth = g * u + h * v + 1.0;
        ((a * u + b * v + c) / depth, (d * u + e * v + f) / depth)
    }
}

/// A code's modules, `true` for a dark one.
struct Modules {
    size: usize,
    dark: Vec<bool>,
}

impl Modules {
    fn blank(size: usize) -> Self {
        Self {
            size,
            dark: vec![false; size * size],
        }
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn version(&self) -> usize {
        (self.size - 17) / 4
    }

    /// The level and the mask, from whichever of their two places reads
    /// better; up to three wrong modules in fifteen correct themselves.
    fn format(&self) -> Option<(usize, usize)> {
        let size = self.size;
        let places: [fn(usize, usize) -> (usize, usize); 2] = [
            |bit, _| match bit {
                0..=5 => (8, bit),
                6 | 7 => (8, bit + 1),
                8 => (7, 8),
                _ => (14 - bit, 8),
            },
            |bit, size| if bit < 8 { (size - 1 - bit, 8) } else { (8, size - 15 + bit) },
        ];
        let read = places.map(|place| {
            (0..15).fold(0u32, |bits, bit| {
                let (x, y) = place(bit, size);
                bits | u32::from(self.at(x, y)) << bit
            })
        });
        let (wrong, value) = (0..32u32)
            .map(|value| {
                let bits = format_bits(value);
                let wrong = read.map(|read| (read ^ bits).count_ones());
                (wrong[0].min(wrong[1]), value as usize)
            })
            .min()?;
        (wrong <= 3).then_some((LEVELS[value >> 3], value & 7))
    }

    /// Whether a module belongs to a pattern and carries no data.
    fn fixed(&self, centres: &[usize], x: usize, y: usize) -> bool {
        let size = self.size;
        let finder = (x < 9 && y < 9) || (x + 8 >= size && y < 9) || (x < 9 && y + 8 >= size);
        let timing = x == 6 || y == 6;
        let version = self.version() >= 7 && ((x < 6 && y + 11 >= size) || (y < 6 && x + 11 >= size));
        if finder || timing || version {
            return true;
        }
        let near = |at: usize| centres.iter().copied().find(|centre| at.abs_diff(*centre) <= 2);
        let (Some(column), Some(row)) = (near(x), near(y)) else {
            return false;
        };
        // None where a finder is.
        let last = size - 7;
        !matches!((column, row), (6, 6)) && (column, row) != (6, last) && (column, row) != (last, 6)
    }

    /// The codewords as they lie in the code.
    fn words(&self, mask: usize) -> Vec<u8> {
        let centres = alignments(self.version());
        let mut bits = Vec::with_capacity(self.size * self.size);
        let columns = (0..self.size).rev().filter(|column| *column != 6).collect::<Vec<_>>();
        for (pair, columns) in columns.chunks(2).enumerate() {
            for step in 0..self.size {
                let y = if pair % 2 == 0 { self.size - 1 - step } else { step };
                for &x in columns {
                    if !self.fixed(&centres, x, y) {
                        bits.push(self.at(x, y) != masked(mask, x, y));
                    }
                }
            }
        }
        bits.as_chunks::<8>().0.iter().map(|byte| byte.iter().fold(0, |word, bit| word << 1 | u8::from(*bit))).collect()
    }

    /// What the code says, also if it is mirrored: some phones show one so.
    fn said(&self) -> Option<String> {
        self.text().or_else(|| self.mirrored().text())
    }

    fn mirrored(&self) -> Self {
        let mut mirrored = Self::blank(self.size);
        for y in 0..self.size {
            for x in 0..self.size {
                mirrored.dark[y * self.size + x] = self.at(y, x);
            }
        }
        mirrored
    }

    fn text(&self) -> Option<String> {
        let (level, mask) = self.format()?;
        let version = self.version();
        let words = self.words(mask);
        let count = usize::from(BLOCKS[level][version - 1]);
        let correction = usize::from(CORRECTION[level][version - 1]);
        // The later blocks have one data codeword more where it does not
        // come out even.
        let (length, longer) = (words.len() / count, words.len() % count);
        let data = length.checked_sub(correction)?;
        let mut blocks = vec![Vec::with_capacity(length + 1); count];
        let mut words = words.into_iter();
        for ix in 0..=data {
            for (at, block) in blocks.iter_mut().enumerate() {
                if ix < data || at >= count - longer {
                    block.push(words.next()?);
                }
            }
        }
        for _ in 0..correction {
            for block in &mut blocks {
                block.push(words.next()?);
            }
        }
        let mut message = Vec::new();
        for mut block in blocks {
            correct(&mut block, correction)?;
            block.truncate(block.len() - correction);
            message.extend(block);
        }
        decoded(&message, version)
    }
}

fn masked(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (x / 3 + y / 2).is_multiple_of(2),
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3).is_multiple_of(2),
        _ => ((x + y) % 2 + x * y % 3).is_multiple_of(2),
    }
}

/// The fifteen bits a level and mask are written as.
fn format_bits(value: u32) -> u32 {
    let mut left = value;
    for _ in 0..10 {
        left = (left << 1) ^ ((left >> 9) * 0x537);
    }
    ((value << 10) | left) ^ 0x5412
}

/// The centres of a version's alignment patterns, on both axes.
fn alignments(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let step = (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
    let end = version * 4 + 10;
    std::iter::once(6).chain((0..count - 1).rev().map(|ix| end - ix * step)).collect()
}

/// The product of two bytes in the field the correction works in.
fn times(a: u8, b: u8) -> u8 {
    let mut product: u16 = 0;
    for bit in (0..8).rev() {
        product = (product << 1) ^ ((product >> 7) * 0x11D);
        product ^= u16::from(b >> bit & 1) * u16::from(a);
    }
    product as u8
}

fn power(base: u8, exponent: usize) -> u8 {
    (0..exponent % 255).fold(1, |product, _| times(product, base))
}

/// What times `value` is 1; `value` is not 0.
fn inverse(value: u8) -> u8 {
    power(value, 254)
}

/// A polynomial, its lowest term first, at `x`.
fn value(terms: &[u8], x: u8) -> u8 {
    terms.iter().rev().fold(0, |sum, term| times(sum, x) ^ term)
}

/// Puts a block right by its last `correction` codewords; None if more is
/// wrong than they can mend.
fn correct(block: &mut [u8], correction: usize) -> Option<()> {
    let check = |block: &[u8]| -> Vec<u8> {
        (0..correction)
            .map(|ix| {
                let root = power(2, ix);
                block.iter().fold(0, |sum, word| times(sum, root) ^ word)
            })
            .collect()
    };
    let signs = check(block);
    if signs.iter().all(|sign| *sign == 0) {
        return Some(());
    }
    // Berlekamp and Massey: the shortest polynomial that explains the signs
    // has its roots where the errors are.
    let mut locator = vec![1u8];
    let mut before = vec![1u8];
    let (mut errors, mut gap, mut last) = (0usize, 1usize, 1u8);
    for ix in 0..correction {
        let off = (0..=errors.min(locator.len() - 1)).fold(0, |sum, term| sum ^ times(locator[term], signs[ix - term]));
        if off == 0 {
            gap += 1;
            continue;
        }
        let factor = times(off, inverse(last));
        let old = locator.clone();
        locator.resize(locator.len().max(before.len() + gap), 0);
        for (term, each) in before.iter().enumerate() {
            locator[term + gap] ^= times(*each, factor);
        }
        if errors * 2 <= ix {
            errors = ix + 1 - errors;
            (before, last, gap) = (old, off, 1);
        } else {
            gap += 1;
        }
    }
    if errors * 2 > correction {
        return None;
    }
    // Forney: how wrong each one is.
    let evaluator: Vec<u8> = (0..correction)
        .map(|ix| (0..=ix.min(locator.len() - 1)).fold(0, |sum, term| sum ^ times(locator[term], signs[ix - term])))
        .collect();
    let slope: Vec<u8> = (1..locator.len()).map(|term| if term % 2 == 1 { locator[term] } else { 0 }).collect();
    let mut found = 0;
    for from_end in 0..block.len() {
        let place = power(2, from_end);
        let root = inverse(place);
        if value(&locator, root) != 0 {
            continue;
        }
        let slope = value(&slope, root);
        if slope == 0 {
            return None;
        }
        let at = block.len() - 1 - from_end;
        block[at] ^= times(place, times(value(&evaluator, root), inverse(slope)));
        found += 1;
    }
    (found == errors && check(block).iter().all(|sign| *sign == 0)).then_some(())
}

struct Bits<'a> {
    words: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn left(&self) -> usize {
        self.words.len() * 8 - self.at
    }

    fn take(&mut self, count: usize) -> Option<usize> {
        if count > self.left() {
            return None;
        }
        let taken = (self.at..self.at + count)
            .fold(0, |taken, at| taken << 1 | usize::from(self.words[at / 8] >> (7 - at % 8) & 1));
        self.at += count;
        Some(taken)
    }
}

/// What the data codewords say. Kanji is left out: a code with it reads as
/// none.
fn decoded(words: &[u8], version: usize) -> Option<String> {
    const LETTERS: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
    let size = |sizes: [usize; 3]| sizes[usize::from(version > 9) + usize::from(version > 26)];
    let mut bits = Bits { words, at: 0 };
    let mut said = Vec::new();
    while bits.left() >= 4 {
        match bits.take(4)? {
            0 => break,
            1 => {
                let mut left = bits.take(size([10, 12, 14]))?;
                while left > 0 {
                    let digits = left.min(3);
                    let number = bits.take([0, 4, 7, 10][digits])?;
                    if number >= [1, 10, 100, 1000][digits] {
                        return None;
                    }
                    said.extend(format!("{number:0digits$}").into_bytes());
                    left -= digits;
                }
            }
            2 => {
                let mut left = bits.take(size([9, 11, 13]))?;
                while left > 1 {
                    let pair = bits.take(11)?;
                    said.extend([*LETTERS.get(pair / 45)?, LETTERS[pair % 45]]);
                    left -= 2;
                }
                if left == 1 {
                    said.push(*LETTERS.get(bits.take(6)?)?);
                }
            }
            4 => {
                for _ in 0..bits.take(size([8, 16, 16]))? {
                    said.push(bits.take(8)? as u8);
                }
            }
            // The character set of what follows: UTF-8 shows by itself.
            7 => {
                let rest = match bits.take(8)? {
                    0..=127 => 0,
                    128..=191 => 8,
                    _ => 16,
                };
                bits.take(rest)?;
            }
            _ => return None,
        }
    }
    if said.is_empty() {
        return None;
    }
    // The standard's own set is Latin-1; everyone writes UTF-8.
    Some(String::from_utf8(said).unwrap_or_else(|error| error.into_bytes().iter().map(|&byte| byte as char).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Codes another program (qrencode) made: their size and their rows, the
    // left module the highest bit, dark ones set.
    const SMALL: (usize, &str) = (
        21,
        "1fc97f 105a41 175b5d 174b5d 17515d 105041 1fd57f 001f00 1a6d76 1ba9df 1fe202 18aed9 0bcbf1 001113 \
         1fd785 104473 174386 17588b 1747e1 105e99 1fd3a0",
    );
    const NETWORK: (usize, &str) = (
        29,
        "1fd63f7f 10596d41 174ee05d 17561b5d 174b835d 10454e41 1fd5557f 001dcd00 16efdf4b 04a23d56 1163645e \
         1515e008 0b5e0b3c 00898b00 1f664fff 09b28248 0444309d 0a11b181 136f3430 052928a7 0d6aaff7 0014c314 \
         1fd68752 10580513 174d69fa 175df2ad 17509e25 1042431a 1fd217ae",
    );
    const LARGE: (usize, &str) = (
        53,
        "1fd064ba5bac7f 10482d4f872e41 174838cab8a25d 1746cc910d5d5d 175f817fab2c5d 1058c75164dc41 \
         1fd5555555557f 000e25713a3e00 0fee0ebfc86a31 0b32ca114a251d 00d9d5ae15db92 1184a918c80423 \
         16cf5e5a312946 12962d2d5b04ad 09d77a4e83ea52 13bfd4e65ac58f 0cf7a400adf470 100151f27b97ea \
         124773f4b5696c 00a1915575f8ea 0fc393ebca6a1f 0a35940a48ed95 00775c82ce13d2 153a48cdf41422 \
         11f641df4929fc 1d10a011850319 1f597c15eae95a 0d1632712a1511 0df2975f09e5fc 1589bc7a23451a \
         175b4fba49879c 093c1c1032ba7a 0b5f40d4cde8ae 168d3132698e19 125de1b507f19f 0725326d3a9641 \
         1cc8d7ec45f01e 06285292c91b23 03f8e816a4e48e 03a27e4ff931d0 1063602f0ae46c 16a1ad42f80491 \
         1be7649a65c842 0c3cbe0b342db0 02488fbf6f17fe 0013d371763511 1fd84595aad95e 105f9dd1eaa714 \
         1756a97f5597f8 17523262392701 1750a05cc55854 105f661f7b3c3e 1fca07ab49ad40",
    );

    fn modules((size, rows): (usize, &str)) -> Modules {
        let mut modules = Modules::blank(size);
        for (y, row) in rows.split(' ').enumerate() {
            let row = u64::from_str_radix(row, 16).unwrap();
            for x in 0..size {
                modules.dark[y * size + x] = row >> (size - 1 - x) & 1 == 1;
            }
        }
        modules
    }

    /// A grey picture of the code, `side` cells across, turned by `turn`
    /// degrees, its far side as much smaller as `tilt` says, darker to the
    /// right and grainy.
    fn picture(code: &Modules, side: f32, turn: f32, tilt: f32) -> (Vec<u8>, usize, usize) {
        let (width, height) = (600, 700);
        let (sin, cos) = turn.to_radians().sin_cos();
        let mut noise = 1u32;
        let mut grey = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (dx, dy) = (x as f32 - 300.0, y as f32 - 350.0);
                let depth = 1.0 - tilt * dy / side;
                let (u, v) = ((dx * cos + dy * sin) / depth, (dy * cos - dx * sin) / depth);
                let at = |along: f32| ((along / side + 0.5) * code.size as f32).floor();
                let (u, v) = (at(u), at(v));
                let size = code.size as f32;
                let dark = u >= 0.0 && v >= 0.0 && u < size && v < size && code.at(u as usize, v as usize);
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let light = if dark { 60.0 } else { 200.0 } * (1.0 - 0.5 * x as f32 / width as f32);
                grey.push((light + (noise >> 28) as f32) as u8);
            }
        }
        (grey, width, height)
    }

    fn seen(code: &Modules, side: f32, turn: f32, tilt: f32) -> Option<String> {
        let (grey, width, height) = picture(code, side, turn, tilt);
        read(&grey, width, height)
    }

    #[test]
    fn codes_are_read_turned_tilted_and_in_uneven_light() {
        let large = "Grüße, 0123456789 ".repeat(6);
        for (code, said) in [
            (SMALL, "HTTPS://EXAMPLE.ORG/1"),
            (NETWORK, "WIFI:T:WPA;S:Guests;P:long word;;"),
            (LARGE, &large),
        ] {
            let code = modules(code);
            for (side, turn, tilt) in
                [(300.0, 0.0, 0.0), (400.0, 90.0, 0.0), (330.0, 33.0, 0.0), (380.0, 200.0, 0.25), (360.0, 5.0, -0.25)]
            {
                assert_eq!(seen(&code, side, turn, tilt).as_deref(), Some(said), "{side} {turn} {tilt}");
            }
        }
    }

    #[test]
    fn a_mirrored_code_is_read_too() {
        for (code, said) in [(SMALL, "HTTPS://EXAMPLE.ORG/1"), (NETWORK, "WIFI:T:WPA;S:Guests;P:long word;;")] {
            let code = modules(code).mirrored();
            assert_eq!(code.text(), None);
            for (turn, tilt) in [(0.0, 0.0), (33.0, 0.0), (185.0, 0.2)] {
                assert_eq!(seen(&code, 330.0, turn, tilt).as_deref(), Some(said), "{turn} {tilt}");
            }
        }
    }

    #[test]
    fn a_code_light_on_dark_is_read_too() {
        for (code, said) in [(SMALL, "HTTPS://EXAMPLE.ORG/1"), (NETWORK, "WIFI:T:WPA;S:Guests;P:long word;;")] {
            let (mut grey, width, height) = picture(&modules(code), 330.0, 12.0, 0.2);
            grey.iter_mut().for_each(|cell| *cell = 255 - *cell);
            assert_eq!(read(&grey, width, height).as_deref(), Some(said));
        }
    }

    #[test]
    fn a_damaged_code_is_mended_or_not_read_at_all() {
        let mut code = modules(LARGE);
        let whole = code.text().unwrap();
        // A stain over its middle, which quartile correction mends.
        for y in 22..30 {
            for x in 22..32 {
                code.dark[y * code.size + x] = true;
            }
        }
        assert_eq!(code.text().as_ref(), Some(&whole));
        for y in 12..45 {
            for x in 12..45 {
                code.dark[y * code.size + x] = true;
            }
        }
        assert_eq!(code.text(), None);
    }

    #[test]
    fn a_picture_without_a_code_and_a_size_that_is_wrong_read_as_none() {
        assert_eq!(read(&[200; 100 * 100], 100, 100), None);
        assert_eq!(read(&[200; 100], 100, 100), None);
        assert_eq!(read(&[], 0, 0), None);
        // Stripes are full of runs, and none of them is a finder.
        let stripes: Vec<u8> = (0..300 * 300).map(|at| if at % 300 / 7 % 2 == 0 { 20 } else { 220 }).collect();
        assert_eq!(read(&stripes, 300, 300), None);
        // Lengths that promise more than there is.
        assert_eq!(decoded(&[0x4f, 0xff, 0xff], 1), None);
        assert_eq!(decoded(&[0x1f, 0xff, 0xff], 1), None);
        assert_eq!(decoded(&[0x00], 1), None);
    }
}
