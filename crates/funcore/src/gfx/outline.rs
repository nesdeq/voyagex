use alloc::vec;
use alloc::vec::Vec;

use crate::gfx::Rect;

/// How far, in pixels, straight pieces may lie from the curve they stand for: a sixteenth, as the panel tells 16 grays apart.
const NEAR: f32 = 1.0 / 16.0;
/// The pixels that nothing lies farther off than, and no pen is wider: several times what any picture is wide, so that a wrong number asks for no endless line.
pub const FAR: f32 = 10_000.0;
/// Half the exponent's bias in the bits of an `f32`, from which a root's first guess is made.
const HALF_BIAS: u32 = 0x1FC0_0000;

pub type Point = (f32, f32);

/// The square root, by Newton's steps from a guess that is right in its power of two; 0 of what has none.
pub fn root(value: f32) -> f32 {
    if value.is_nan() || value <= 0.0 {
        return 0.0;
    }
    let guess = f32::from_bits((value.to_bits() >> 1) + HALF_BIAS);
    (0..3).fold(guess, |guess, _| (guess + value / guess) / 2.0)
}

pub fn floor(value: f32) -> i32 {
    let whole = value as i32;
    whole.saturating_sub(i32::from((whole as f32) > value))
}

/// The point that lies so far from another in a direction.
fn off((x, y): Point, (across, down): Point, far: f32) -> Point {
    (x + across * far, y + down * far)
}

/// A map of the plane: (x, y) goes to (ax + cy + e, bx + dy + f).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Map(pub [f32; 6]);

impl Map {
    pub const SAME: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn moved(x: f32, y: f32) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    pub fn scaled(across: f32, down: f32) -> Self {
        Self([across, 0.0, 0.0, down, 0.0, 0.0])
    }

    pub fn at(&self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    /// Where a point of an outline goes: no farther off than anything lies, and to the corner's line where its place is no number.
    pub fn seen(&self, point: Point) -> Point {
        let held = |place: f32| if place.is_nan() { 0.0 } else { place.clamp(-FAR, FAR) };
        let (x, y) = self.at(point);
        (held(x), held(y))
    }

    /// This map after another.
    pub fn after(&self, first: &Self) -> Self {
        let [a, b, c, d, ..] = self.0;
        let [p, q, r, s, t, u] = first.0;
        let (e, f) = self.at((t, u));
        Self([a * p + c * q, b * p + d * q, a * r + c * s, b * r + d * s, e, f])
    }

    /// How much larger it makes an area.
    fn growth(&self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        a * d - b * c
    }

    /// The map that leads back; none where everything falls into a line.
    pub fn back(&self) -> Option<Self> {
        let ([a, b, c, d, e, f], growth) = (self.0, self.growth());
        let turned = Self([d / growth, -b / growth, -c / growth, a / growth, 0.0, 0.0]);
        let (x, y) = turned.at((e, f));
        let [p, q, r, s, ..] = turned.0;
        (growth != 0.0).then_some(Self([p, q, r, s, -x, -y]))
    }

    /// How much longer it makes a length, taken over all directions.
    pub fn scale(&self) -> f32 {
        let growth = self.growth();
        root(if growth < 0.0 { -growth } else { growth })
    }

    /// How much longer it makes what lies across, and what lies down.
    pub fn sides(&self) -> (f32, f32) {
        let [a, b, c, d, ..] = self.0;
        (root(a * a + b * b), root(c * c + d * d))
    }
}

/// A line of straight pieces, and whether it leads back to its beginning.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub points: Vec<Point>,
    pub is_closed: bool,
}

/// A piece of a path's data.
enum Part {
    Letter(u8),
    Number(f32),
}

/// The letters and numbers of a path's data; a number ends where the next can no longer be part of it.
fn parts(data: &str) -> impl Iterator<Item = Part> {
    let mut rest = data;
    core::iter::from_fn(move || {
        rest = rest.trim_start_matches(|character: char| character.is_whitespace() || character == ',');
        let first = *rest.as_bytes().first()?;
        if first.is_ascii_alphabetic() {
            rest = &rest[1..];
            return Some(Part::Letter(first));
        }
        let (mut has_point, mut before) = (false, b'e');
        let end = rest.bytes().position(|byte| {
            let is_part = match byte {
                b'0'..=b'9' | b'e' | b'E' => true,
                b'+' | b'-' => matches!(before, b'e' | b'E'),
                b'.' => !core::mem::replace(&mut has_point, true),
                _ => false,
            };
            before = byte;
            !is_part
        });
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        Some(Part::Number(number.parse().ok()?))
    })
}

/// The lines a path's data draws, under a map: moves, straight lines, curves of the third degree and the ways back, all that drawings made from print hold.
pub fn lines(data: &str, map: &Map) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let seen = |point: Point| map.seen(point);
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let mut letter = b'M';
    let mut numbers: Vec<f32> = Vec::new();
    for part in parts(data) {
        match part {
            Part::Letter(b'Z' | b'z') => {
                if let Some(line) = lines.last_mut() {
                    line.is_closed = true;
                }
                at = start;
                letter = b'M';
                numbers.clear();
                continue;
            }
            Part::Letter(next) => {
                letter = next;
                numbers.clear();
                continue;
            }
            Part::Number(number) => numbers.push(number),
        }
        let (x, y) = if letter.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        let end = match (letter.to_ascii_uppercase(), numbers.as_slice()) {
            (b'M' | b'L', [across, down]) | (b'C', [_, _, _, _, across, down]) => (x + across, y + down),
            (b'H', [across]) => (x + across, at.1),
            (b'V', [down]) => (at.0, y + down),
            _ => continue,
        };
        if letter.eq_ignore_ascii_case(&b'M') {
            start = end;
            lines.push(Line { points: vec![seen(end)], is_closed: false });
            // Further points after a move are lines.
            letter = if letter == b'M' { b'L' } else { b'l' };
        } else {
            // A path that goes on after its way back begins a line where that led.
            if lines.last().is_none_or(|line| line.is_closed) {
                lines.push(Line { points: vec![seen(at)], is_closed: false });
            }
            let Some(line) = lines.last_mut() else { continue };
            if let [a, b, c, d, _, _] = numbers[..] {
                bend(&mut line.points, [at, (x + a, y + b), (x + c, y + d), end].map(seen));
            } else {
                line.points.push(seen(end));
            }
        }
        at = end;
        numbers.clear();
    }
    lines.retain(|line| line.points.len() > 1);
    lines
}

/// Adds a curve of the third degree to the line that stands at its beginning, in as many pieces as keep near to it.
fn bend(points: &mut Vec<Point>, [p, q, r, s]: [Point; 4]) {
    let turn = |a: Point, b: Point, c: Point| {
        let (x, y) = (a.0 - 2.0 * b.0 + c.0, a.1 - 2.0 * b.1 + c.1);
        x * x + y * y
    };
    // Wang's formula for the pieces a curve of this degree takes.
    let most = root(turn(p, q, r).max(turn(q, r, s)));
    let pieces = floor(root(0.75 * most / NEAR)) + 1;
    for piece in 1..=pieces {
        let t = piece as f32 / pieces as f32;
        let u = 1.0 - t;
        let parts = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let sum = |of: fn(Point) -> f32| parts[0] * of(p) + parts[1] * of(q) + parts[2] * of(r) + parts[3] * of(s);
        points.push((sum(|point| point.0), sum(|point| point.1)));
    }
}

/// How a line ends, and how two of its pieces meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cap {
    #[default]
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Join {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// What draws a line: its width, its ends, its corners with how far a sharp one may reach in widths, and the lengths of its dashes and gaps in turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pen {
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub miter: f32,
    pub dashes: Vec<f32>,
}

impl Pen {
    /// The areas the pen covers along a line.
    pub fn stroke(&self, line: &Line) -> Vec<Vec<Point>> {
        let mut line = line.clone();
        line.points.dedup();
        if line.is_closed && line.points.first() == line.points.last() {
            line.points.pop();
        }
        if self.dashes.iter().sum::<f32>() > NEAR {
            return self.dashed(&line).iter().flat_map(|dash| self.whole(dash)).collect();
        }
        self.whole(&line)
    }

    fn whole(&self, line: &Line) -> Vec<Vec<Point>> {
        let half = self.width / 2.0;
        let back: Vec<Point> = line.points.iter().rev().copied().collect();
        match line.points.as_slice() {
            [] => Vec::new(),
            [_] if self.cap == Cap::Butt => Vec::new(),
            [point] => {
                let mut area = Vec::new();
                self.end(&mut area, *point, (0.0, -1.0), (1.0, 0.0), half);
                self.end(&mut area, *point, (0.0, 1.0), (-1.0, 0.0), half);
                vec![area]
            }
            points if line.is_closed && points.len() > 2 => {
                [points, &back].map(|points| self.side(points, true, half)).into()
            }
            points => {
                let mut area = self.side(points, false, half);
                for (points, ends) in [(points, true), (back.as_slice(), false)] {
                    let (last, before) = (points[points.len() - 1], points[points.len() - 2]);
                    let (ahead, beside) = ways(before, last);
                    self.end(&mut area, last, beside, ahead, half);
                    if ends {
                        area.extend(self.side(&back, false, half));
                    }
                }
                vec![area]
            }
        }
    }

    /// The edge of what the pen covers at one side of a line.
    fn side(&self, points: &[Point], is_closed: bool, half: f32) -> Vec<Point> {
        let count = points.len();
        let pieces = if is_closed { count } else { count - 1 };
        let way = |piece: usize| ways(points[piece % count], points[(piece + 1) % count]);
        let mut edge = Vec::new();
        for piece in 0..pieces {
            let (ahead, beside) = way(piece);
            let end = points[(piece + 1) % count];
            edge.extend([off(points[piece], beside, half), off(end, beside, half)]);
            if piece + 1 == pieces && !is_closed {
                break;
            }
            let (next_ahead, next) = way(piece + 1);
            if next_ahead.0 * beside.0 + next_ahead.1 * beside.1 >= 0.0 {
                // At the inner side of a corner the edge leads through the corner itself.
                edge.push(end);
                continue;
            }
            let sum = (beside.0 + next.0, beside.1 + next.1);
            let square = sum.0 * sum.0 + sum.1 * sum.1;
            match self.join {
                Join::Round => arc(&mut edge, end, beside, next, ahead, half),
                // A corner's tip lies 2 / |sum| of half a width away from it.
                Join::Miter if square * self.miter * self.miter >= 4.0 => edge.push(off(end, sum, 2.0 * half / square)),
                Join::Miter | Join::Bevel => {}
            }
        }
        edge
    }

    /// Leads the edge around the end of a line, from this side of it to the other.
    fn end(&self, edge: &mut Vec<Point>, at: Point, beside: Point, ahead: Point, half: f32) {
        let other = (-beside.0, -beside.1);
        match self.cap {
            Cap::Butt => {}
            Cap::Square => edge.extend([beside, other].map(|side| off(off(at, side, half), ahead, half))),
            Cap::Round => {
                edge.push(off(at, beside, half));
                arc(edge, at, beside, other, ahead, half);
                edge.push(off(at, other, half));
            }
        }
    }

    /// The dashes of a line.
    fn dashed(&self, line: &Line) -> Vec<Line> {
        let mut points = line.points.clone();
        if line.is_closed {
            points.extend(line.points.first());
        }
        let mut dashes = Vec::new();
        let (mut place, mut left) = (0, self.dashes[0]);
        let mut dash = vec![points[0]];
        for pair in points.windows(2) {
            let (mut from, to) = (pair[0], pair[1]);
            loop {
                let (x, y) = (to.0 - from.0, to.1 - from.1);
                let length = root(x * x + y * y);
                if length <= left {
                    left -= length;
                    dash.push(to);
                    break;
                }
                from = off(from, (x / length, y / length), left);
                dash.push(from);
                if place % 2 == 0 {
                    dashes.push(Line { points: core::mem::take(&mut dash), is_closed: false });
                }
                dash = vec![from];
                place += 1;
                // A gap of nothing would never be passed.
                left = self.dashes[place % self.dashes.len()].max(NEAR);
            }
        }
        if place % 2 == 0 {
            dashes.push(Line { points: dash, is_closed: false });
        }
        dashes.iter_mut().for_each(|dash| dash.points.dedup());
        dashes
    }
}

/// The directions of a piece of a line and of its side, each of length one.
fn ways(from: Point, to: Point) -> (Point, Point) {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let length = root(x * x + y * y);
    let (x, y) = (x / length, y / length);
    ((x, y), (y, -x))
}

/// Adds the points of an arc between two directions from its centre, halved until its pieces keep near to it.
fn arc(edge: &mut Vec<Point>, centre: Point, from: Point, to: Point, ahead: Point, radius: f32) {
    let sum = (from.0 + to.0, from.1 + to.1);
    let length = root(sum.0 * sum.0 + sum.1 * sum.1);
    if radius * (1.0 - length / 2.0) <= NEAR {
        return;
    }
    let middle = if length > NEAR { (sum.0 / length, sum.1 / length) } else { ahead };
    arc(edge, centre, from, middle, ahead, radius);
    edge.push(off(centre, middle, radius));
    arc(edge, centre, middle, to, ahead, radius);
}

/// The pixels that hold every point.
pub fn bounds<'a>(points: impl Iterator<Item = &'a Point>) -> Rect {
    let mut sides = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in points {
        sides = [sides[0].min(*x), sides[1].min(*y), sides[2].max(*x), sides[3].max(*y)];
    }
    if sides[0] > sides[2] {
        return Rect::default();
    }
    let [left, top, right, bottom] = sides.map(|side| floor(side.clamp(-FAR, FAR)));
    Rect { left, top, width: right + 1 - left, height: bottom + 1 - top }
}

/// How much of each pixel of a part of the plane areas cover, kept as how much the cover of a row changes from pixel to pixel.
pub struct Cover {
    area: Rect,
    changes: Vec<f32>,
}

impl Cover {
    pub fn new(area: Rect) -> Self {
        let (width, height) = (area.width.max(0) as usize, area.height.max(0) as usize);
        Self { area, changes: vec![0.0; (width + 2) * height] }
    }

    /// Adds an area within these points, which counts once for each time they lead around it.
    pub fn add(&mut self, points: &[Point]) {
        let corner = (self.area.left as f32, self.area.top as f32);
        let here = |at: usize| (points[at].0 - corner.0, points[at].1 - corner.1);
        for at in 0..points.len() {
            self.edge(here(at), here((at + 1) % points.len()));
        }
    }

    fn edge(&mut self, from: Point, to: Point) {
        let (way, (top, bottom)) = if from.1 < to.1 { (1.0, (from, to)) } else { (-1.0, (to, from)) };
        let (width, height) = (self.area.width.max(0) as f32, self.area.height.max(0) as f32);
        let (start, end) = (top.1.max(0.0), bottom.1.min(height));
        if start >= end || width == 0.0 {
            return;
        }
        let slope = (bottom.0 - top.0) / (bottom.1 - top.1);
        let x_at = |y: f32| (top.0 + (y - top.1) * slope).clamp(0.0, width);
        for row in start as usize..=(end as usize).min(self.area.height as usize - 1) {
            let (upper, lower) = (start.max(row as f32), end.min(row as f32 + 1.0));
            if upper >= lower {
                continue;
            }
            let (one, other) = (x_at(upper), x_at(lower));
            let (left, right) = (one.min(other), one.max(other));
            let changes = &mut self.changes[row * (width as usize + 2)..];
            let tall = way * (lower - upper);
            let (first, last) = (left as usize, right as usize);
            if first == last {
                let beside = (left + right) / 2.0 - first as f32;
                changes[first] += tall * (1.0 - beside);
                changes[first + 1] += tall * beside;
                continue;
            }
            // Between two pixels' borders the edge passes the same part of its height for each pixel of its way.
            let mut before = 0.0;
            for (pixel, change) in (first..=last).zip(&mut changes[first..]) {
                let (enters, leaves) = (left.max(pixel as f32), right.min(pixel as f32 + 1.0));
                let part = tall * (leaves - enters) / (right - left);
                let beside = (enters + leaves) / 2.0 - pixel as f32;
                *change += before + part * (1.0 - beside);
                before = part * beside;
            }
            changes[last + 1] += before;
        }
    }

    /// Hands on each pixel that is covered with how much of it is; where an area counts twice it is covered, or left out.
    pub fn each(&self, is_even_odd: bool, mut take: impl FnMut(i32, i32, f32)) {
        let width = self.area.width.max(0) as usize;
        for (row, changes) in self.changes.chunks_exact(width + 2).enumerate() {
            let mut sum = 0.0;
            for (pixel, change) in changes[..width].iter().enumerate() {
                sum += change;
                let count = if sum < 0.0 { -sum } else { sum };
                let cover = match is_even_odd {
                    true => {
                        let odd = count % 2.0;
                        if odd > 1.0 { 2.0 - odd } else { odd }
                    }
                    false => count.min(1.0),
                };
                // What rounding leaves of nothing is nothing.
                if cover > NEAR / 4.0 {
                    take(self.area.left + pixel as i32, self.area.top + row as i32, cover);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cover of each pixel of a small plane in hundredths.
    fn covered(areas: &[Vec<Point>], is_even_odd: bool, width: i32, height: i32) -> Vec<i32> {
        let mut cover = Cover::new(Rect { left: 0, top: 0, width, height });
        areas.iter().for_each(|area| cover.add(area));
        let mut pixels = vec![0; (width * height) as usize];
        cover.each(is_even_odd, |x, y, part| pixels[(y * width + x) as usize] = (part * 100.0 + 0.5) as i32);
        pixels
    }

    fn areas(data: &str) -> Vec<Vec<Point>> {
        lines(data, &Map::SAME).into_iter().map(|line| line.points).collect()
    }

    #[test]
    fn numbers_run_together_in_a_paths_data() {
        let path = lines("M.5-1.5.25,2e1h1V3zl2 0", &Map::SAME);
        assert_eq!(path[0].points, [(0.5, -1.5), (0.25, 20.0), (1.25, 20.0), (1.25, 3.0)]);
        assert!(path[0].is_closed, "and back to its beginning");
        assert_eq!(path[1].points, [(0.5, -1.5), (2.5, -1.5)], "from which the next line goes on");
        assert!(lines("M 0 0 M 1 1", &Map::SAME).is_empty(), "a move alone draws nothing");
        let curves = lines("M0 0C0 9 9 9 9 0 9-9 18-9 18 0", &Map::SAME);
        assert!(curves[0].points.contains(&(9.0, 0.0)), "a curve has six numbers, and another may follow it");
        assert_eq!(curves[0].points.last(), Some(&(18.0, 0.0)));
        let far = lines("M0 0C0 1e30 1e38 1e38 1e39 1L-1e30 0", &Map::SAME);
        assert!(far[0].points.iter().all(|(x, y)| x.abs() <= FAR && y.abs() <= FAR), "nothing lies beyond sight");
        assert_eq!(lines("M0 0L4 4\u{2212}1 2", &Map::SAME)[0].points.len(), 2, "what is no number ends the data");
        assert_eq!((floor(-1e30), floor(1e30)), (i32::MIN, i32::MAX));
        let vast = [(-1e30, f32::NAN), (1e30, 2.0)];
        assert_eq!(bounds(vast.iter()), Rect { left: -10_000, top: 2, width: 20_001, height: 1 });
    }

    #[test]
    fn areas_cover_the_parts_of_pixels() {
        assert_eq!(covered(&areas("M.5 0H2V1.5H.5Z"), false, 3, 2), [50, 100, 0, 25, 50, 0]);
        assert_eq!(covered(&areas("M0 0L4 4H0Z"), false, 4, 4)[..6], [50, 0, 0, 0, 100, 50], "a slanted edge halves");
        let clipped = covered(&areas("M-5-5H9V9H-5Z"), false, 2, 2);
        assert_eq!(clipped, [100; 4], "what leaves the plane still covers what is in it");
        let twice = areas("M0 0H4V1H0ZM1 0H3V1H1Z");
        assert_eq!(covered(&twice, false, 4, 1), [100; 4], "an area within another is covered");
        assert_eq!(covered(&twice, true, 4, 1), [100, 0, 0, 100], "or a hole");
        let hole = areas("M0 0H4V1H0ZM1 0V1H3V0Z");
        assert_eq!(covered(&hole, false, 4, 1), [100, 0, 0, 100], "as it is where it is led around the other way");
    }

    #[test]
    fn curves_keep_near_to_their_form() {
        // Four curves stand for a circle of radius 10 within a thousandth of it.
        let k = 5.523;
        let circle = format!(
            "M20 10C20 {a} {a} 20 10 20C{b} 20 0 {a} 0 10C0 {b} {b} 0 10 0C{a} 0 20 {b} 20 10Z",
            a = 10.0 + k,
            b = 10.0 - k
        );
        let sum: i32 = covered(&areas(&circle), false, 20, 20).iter().sum();
        // A circle smaller by what the pieces may lie off has 31024.
        assert!((31_024..31_500).contains(&sum), "{sum} hundredths, where the circle has 31416");
    }

    #[test]
    fn pens_cover_the_sides_of_a_line() {
        let pen = Pen { width: 2.0, miter: 10.0, ..Pen::default() };
        let drawn = |pen: &Pen, data: &str, width, height| {
            let areas: Vec<_> = lines(data, &Map::SAME).iter().flat_map(|line| pen.stroke(line)).collect();
            covered(&areas, false, width, height)
        };
        let row = |pen: &Pen| drawn(pen, "M2 1H4", 6, 2)[..6].to_vec();
        assert_eq!(row(&pen), [0, 0, 100, 100, 0, 0], "no further than its ends");
        assert_eq!(row(&Pen { cap: Cap::Square, ..pen.clone() }), [0, 100, 100, 100, 100, 0]);
        let round = row(&Pen { cap: Cap::Round, ..pen.clone() });
        assert!((70..85).contains(&round[1]) && round[1] == round[4], "{round:?}: a quarter of a circle");
        let ring = drawn(&pen, "M1 1H5V5H1Z", 6, 6);
        assert_eq!((ring[0], ring[7], ring[14], ring[35]), (100, 100, 0, 100), "sharp corners around an empty middle");
        let bevel = drawn(&Pen { join: Join::Bevel, ..pen.clone() }, "M1 1H5V5H1Z", 6, 6);
        assert_eq!(bevel[0], 50, "a corner that is cut");
        let dashed = Pen { dashes: vec![2.0, 1.0], ..pen };
        assert_eq!(drawn(&dashed, "M0 1H7", 8, 2)[..8], [100, 100, 0, 100, 100, 0, 100, 0]);
        let dot = Pen { cap: Cap::Round, ..dashed };
        assert!(drawn(&Pen { dashes: Vec::new(), ..dot }, "M2 1L2 1", 4, 2)[1] > 70, "a line of no length is a dot");
    }

    #[test]
    fn maps_lead_there_and_back() {
        let map = Map::moved(3.0, 4.0).after(&Map([0.0, 2.0, -2.0, 0.0, 0.0, 0.0]));
        assert_eq!(map.at((1.0, 0.0)), (3.0, 6.0), "turned and made twice as large, then moved");
        assert_eq!(map.back().map(|back| back.at((3.0, 6.0))), Some((1.0, 0.0)));
        assert!((map.scale() - 2.0).abs() < 1e-3);
        assert_eq!(Map::scaled(1.0, 0.0).back(), None);
        assert_eq!((floor(-0.5), floor(2.5), root(0.0)), (-1, 2, 0.0));
    }
}
