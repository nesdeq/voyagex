mod tables;

use alloc::vec;
use alloc::vec::Vec;

use crate::codec::bytes::{le16, le32};
use crate::codec::{Flaw, HELD_MOST};
use tables::{FIRST, OTHERS, SUBMODES, TOKENS, UPDATES};

const CONTAINER: &[u8] = b"RIFF";
const KIND: &[u8] = b"WEBP";
/// The chunk that holds a picture coded as a key frame of VP8.
const LOSSY: &[u8] = b"VP8 ";
const HEAD: usize = 12;
const CHUNK_HEAD: usize = 8;
const START_CODE: &[u8] = &[0x9D, 0x01, 0x2A];
/// The bytes of a frame before its first partition.
const FRAME_HEAD: usize = 10;
/// The bits of a side's length; the two above them ask for a larger showing.
const SIDE: u16 = 0x3FFF;
/// The pixels of a macroblock's side and of a subblock's.
const MACRO: usize = 16;
const SUB: usize = 4;
const EVEN: u8 = 128;
const SEGMENTS: usize = 4;
const MOST_QUANTISER: i32 = 127;
const MOST_LEVEL: i32 = 63;
/// What stands for the pixels above the picture, and for those left of it.
const ABOVE: u8 = 127;
const LEFT: u8 = 129;

/// The modes a macroblock's light is foretold by (RFC 6386, 11.2), and the tree and the probabilities they are coded with.
const DC: u8 = 0;
const VERTICAL: u8 = 1;
const HORIZONTAL: u8 = 2;
const SUBBLOCKS: u8 = 4;
const MODE_TREE: [i8; 8] = [-4, 2, 4, 6, 0, -1, -2, -3];
const MODES: [u8; 4] = [145, 156, 163, 128];
const COLOUR_TREE: [i8; 6] = [0, 2, -1, 4, -2, -3];
const COLOURS: [u8; 3] = [142, 114, 183];
/// The ten modes of a subblock: the mean, true motion, down, across, and the six slants (RFC 6386, 11.2).
const SUBMODE_TREE: [i8; 18] = [0, 2, -1, 4, -2, 6, 8, 12, -3, 10, -5, -6, -4, 14, -7, 16, -8, -9];
/// The subblocks' mode that each mode of a whole macroblock counts as beside it.
const AS_SUBMODE: [u8; 4] = [0, 2, 3, 1];
const SEGMENT_TREE: [i8; 6] = [2, 4, 0, -1, -2, -3];

/// The tokens of coefficients: the values 0 to 4, six ranges by their bits' probabilities and first values, and the block's end (RFC 6386, 13.2).
const TOKEN_TREE: [i8; 22] = [-11, 2, 0, 4, -1, 6, 8, 12, -2, 10, -3, -4, 14, 16, -5, -6, 18, 20, -7, -8, -9, -10];
const END: u8 = 11;
const FIRST_RANGE: u8 = 5;
const RANGES: [(i32, &[u8]); 6] = [
    (5, &[159]),
    (7, &[165, 145]),
    (11, &[173, 148, 140]),
    (19, &[176, 155, 140, 135]),
    (35, &[180, 157, 141, 134, 130]),
    (67, &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129]),
];
const BANDS: [usize; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
/// The planes the tokens' probabilities are kept by: light after its means, the means, colour, light with its means.
const AFTER_MEANS: usize = 0;
const MEANS: usize = 1;
const COLOUR: usize = 2;
const WHOLE: usize = 3;
/// Where a macroblock's edge keeps which of its blocks held coefficients: four of light, two of each colour, the means.
const EDGE: usize = 9;
const EDGE_MEANS: usize = 8;

type Probabilities = [[[[u8; 11]; 3]; 8]; 4];
type Block = [i16; 16];

/// The decoder of bits of known probability (RFC 6386, 7.3); past the data's end it reads zeroes.
struct Bools<'a> {
    data: &'a [u8],
    value: u32,
    range: u32,
    shifted: u32,
}

impl<'a> Bools<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut bools = Self { data, value: 0, range: 255, shifted: 0 };
        bools.value = bools.byte() << 8 | bools.byte();
        bools
    }

    fn byte(&mut self) -> u32 {
        let Some((first, rest)) = self.data.split_first() else { return 0 };
        self.data = rest;
        u32::from(*first)
    }

    /// A bit that is 0 with this probability, of 256.
    fn read(&mut self, probability: u8) -> bool {
        let split = 1 + (((self.range - 1) * u32::from(probability)) >> 8);
        let is_set = self.value >= split << 8;
        if is_set {
            self.range -= split;
            self.value -= split << 8;
        } else {
            self.range = split;
        }
        while self.range < 128 {
            self.value <<= 1;
            self.range <<= 1;
            self.shifted += 1;
            if self.shifted == 8 {
                self.shifted = 0;
                self.value |= self.byte();
            }
        }
        is_set
    }

    fn flag(&mut self) -> bool {
        self.read(EVEN)
    }

    /// A number of this many bits, the highest first.
    fn number(&mut self, bits: u32) -> i32 {
        (0..bits).fold(0, |number, _| number << 1 | i32::from(self.flag()))
    }

    /// A number of this many bits with its sign after it, where a flag says that there is one.
    fn given(&mut self, bits: u32) -> Option<i32> {
        self.flag().then(|| {
            let number = self.number(bits);
            if self.flag() { -number } else { number }
        })
    }

    /// The leaf of a tree that the bits lead to from a place in it: a branch is the place of the next pair, a leaf its value below zero.
    fn leaf(&mut self, tree: &[i8], probabilities: &[u8], from: usize) -> u8 {
        let mut at = from;
        loop {
            match tree[at + usize::from(self.read(probabilities[at / 2]))] {
                branch if branch > 0 => at = branch as usize,
                leaf => return leaf.unsigned_abs(),
            }
        }
    }
}

/// What a segment's macroblocks are multiplied by: the first and the other coefficients of the light, and of its means.
#[derive(Clone, Copy, Default)]
struct Factors {
    light: [i32; 2],
    means: [i32; 2],
}

/// How the edges of the picture's blocks are smoothed (RFC 6386, 9.4 and 15.4).
struct Smoothing {
    is_simple: bool,
    level: i32,
    sharpness: i32,
    /// What is added to the level of every macroblock, and of one foretold by subblocks.
    deltas: [i32; 2],
}

/// A frame's header.
struct Header {
    /// The probabilities of a macroblock's segment, where each names its own.
    segment_tree: Option<[u8; 3]>,
    factors: [Factors; SEGMENTS],
    levels: [i32; SEGMENTS],
    smoothing: Smoothing,
    partitions: usize,
    tokens: Probabilities,
    /// The probability that a macroblock has coefficients, where each says whether it has.
    coded: Option<u8>,
}

impl Header {
    fn read(bools: &mut Bools) -> Self {
        // The colours' space and whether sums need clamping, which they are whatever it says.
        bools.number(2);
        let has_segments = bools.flag();
        let (mut has_map, mut is_absolute) = (false, false);
        let (mut quantisers, mut strengths) = ([0; SEGMENTS], [0; SEGMENTS]);
        let mut segment_tree = [255; 3];
        if has_segments {
            has_map = bools.flag();
            if bools.flag() {
                is_absolute = bools.flag();
                quantisers = quantisers.map(|_| bools.given(7).unwrap_or(0));
                strengths = strengths.map(|_| bools.given(6).unwrap_or(0));
            }
            if has_map {
                segment_tree = segment_tree.map(|_| if bools.flag() { bools.number(8) as u8 } else { 255 });
            }
        }
        let (is_simple, level, sharpness) = (bools.flag(), bools.number(6), bools.number(3));
        let mut deltas = [0; 2];
        if bools.flag() && bools.flag() {
            // Four for the frames a macroblock is foretold from and four for how; a key frame uses the first of each.
            let given: [i32; 8] = core::array::from_fn(|_| bools.given(6).unwrap_or(0));
            deltas = [given[0], given[4]];
        }
        let partitions = 1 << bools.number(2);
        let base = bools.number(7);
        // Of the light's first coefficients, of its means' first and others, and of the colours'.
        let [light, means, others, ..]: [i32; 5] = core::array::from_fn(|_| bools.given(4).unwrap_or(0));
        let factors = quantisers.map(|quantiser| {
            let base = if is_absolute { quantiser } else { base + quantiser };
            let at = |delta: i32| (base.clamp(0, MOST_QUANTISER) + delta).clamp(0, MOST_QUANTISER) as usize;
            Factors {
                light: [i32::from(FIRST[at(light)]), i32::from(OTHERS[at(0)])],
                means: [i32::from(FIRST[at(means)]) * 2, (i32::from(OTHERS[at(others)]) * 155 / 100).max(8)],
            }
        });
        let levels = strengths.map(|strength| if is_absolute { strength } else { level + strength });
        // Whether the probabilities that follow hold for later frames, of which there are none.
        bools.flag();
        let mut tokens = TOKENS;
        let places = tokens.iter_mut().flatten().flatten().flatten();
        for (token, update) in places.zip(UPDATES.iter().flatten().flatten().flatten()) {
            if bools.read(*update) {
                *token = bools.number(8) as u8;
            }
        }
        let coded = bools.flag().then(|| bools.number(8) as u8);
        Self {
            segment_tree: has_map.then_some(segment_tree),
            factors,
            levels,
            smoothing: Smoothing { is_simple, level, sharpness, deltas },
            partitions,
            tokens,
            coded,
        }
    }
}

/// Reads a block's coefficients from one on, multiplied and in the order of their rows; tells whether there were any.
fn coefficients(
    bools: &mut Bools,
    tokens: &[[[u8; 11]; 3]; 8],
    context: usize,
    first: usize,
    factors: [i32; 2],
    block: &mut Block,
) -> bool {
    let (mut at, mut context, mut is_after_zero) = (first, context, false);
    while at < block.len() {
        // No block ends after a zero.
        let token = bools.leaf(&TOKEN_TREE, &tokens[BANDS[at]][context], if is_after_zero { 2 } else { 0 });
        let value = match token {
            END => break,
            0..FIRST_RANGE => i32::from(token),
            range => {
                let (least, bits) = RANGES[usize::from(range - FIRST_RANGE)];
                least + bits.iter().fold(0, |value, bit| value << 1 | i32::from(bools.read(*bit)))
            }
        };
        if value != 0 {
            let value = if bools.flag() { -value } else { value };
            block[ZIGZAG[at]] = (value * factors[usize::from(at > 0)]) as i16;
        }
        is_after_zero = value == 0;
        context = value.min(2) as usize;
        at += 1;
    }
    at > first
}

/// The first coefficients of a macroblock's sixteen blocks from the block of their means (RFC 6386, 14.3).
fn means(block: &Block) -> Block {
    let pass = |input: [i32; 4]| {
        let (a, b) = (input[0] + input[3], input[1] + input[2]);
        let (c, d) = (input[1] - input[2], input[0] - input[3]);
        [a + b, c + d, a - b, d - c]
    };
    let mut half = [0i32; 16];
    for column in 0..SUB {
        let sums = pass(core::array::from_fn(|row| i32::from(block[row * SUB + column])));
        (0..SUB).for_each(|row| half[row * SUB + column] = i32::from(sums[row] as i16));
    }
    let mut first = [0i16; 16];
    for (row, output) in half.as_chunks::<SUB>().0.iter().zip(first.as_chunks_mut::<SUB>().0) {
        *output = pass(*row).map(|sum| ((sum + 3) >> 3) as i16);
    }
    first
}

/// What a block's coefficients add to its pixels (RFC 6386, 14.4).
fn inverse(block: &Block) -> [i32; 16] {
    /// The root of two times the sine and the cosine, less one, of a sixteenth turn, of 65536.
    const SINE: i32 = 35_468;
    const COSINE: i32 = 20_091;
    let pass = |input: [i32; 4]| {
        let sine = |value: i32| (value * SINE) >> 16;
        let cosine = |value: i32| value + ((value * COSINE) >> 16);
        let (a, b) = (input[0] + input[2], input[0] - input[2]);
        let (c, d) = (sine(input[1]) - cosine(input[3]), cosine(input[1]) + sine(input[3]));
        [a + d, b + c, b - c, a - d]
    };
    let mut half = [0i32; 16];
    for column in 0..SUB {
        let sums = pass(core::array::from_fn(|row| i32::from(block[row * SUB + column])));
        (0..SUB).for_each(|row| half[row * SUB + column] = i32::from(sums[row] as i16));
    }
    let mut added = [0i32; 16];
    for (row, output) in half.as_chunks::<SUB>().0.iter().zip(added.as_chunks_mut::<SUB>().0) {
        *output = pass(*row).map(|sum| (sum + 4) >> 3);
    }
    added
}

/// A subblock foretold from the pixels around it, which run from the lowest on its left over the corner, the fifth, to the last above and right of it (RFC 6386, 12.3).
fn foretell(mode: u8, around: &[i32; 13]) -> [i32; 16] {
    const CORNER: usize = 4;
    let (above, left) = (|at: usize| around[CORNER + 1 + at], |at: usize| around[CORNER - 1 - at]);
    let two = |at: usize| (around[at] + around[at + 1] + 1) >> 1;
    let three = |at: usize| (around[at - 1] + 2 * around[at] + around[at + 1] + 2) >> 2;
    let last = around.len() - 1;
    core::array::from_fn(|pixel| {
        let (row, column) = (pixel / SUB, pixel % SUB);
        match mode {
            0 => ((0..SUB).map(|at| above(at) + left(at)).sum::<i32>() + 4) >> 3,
            1 => (left(row) + above(column) - around[CORNER]).clamp(0, 255),
            2 => three(CORNER + 1 + column),
            3 if row == 3 => (left(2) + 3 * left(3) + 2) >> 2,
            3 => three(CORNER - 1 - row),
            // Down and left; the last pixel has none beyond it.
            4 if row + column == 6 => (around[last - 1] + 3 * around[last] + 2) >> 2,
            4 => three(CORNER + 2 + row + column),
            // Down and right.
            5 => three(CORNER + column - row),
            // Steeply down and right.
            6 => match (2 * column + 3).checked_sub(row) {
                Some(step) if step >= 3 && row % 2 == 0 => two(CORNER + column - row / 2),
                Some(step) if step >= 2 => three(CORNER + column - row / 2),
                _ => three(CORNER + 1 - row),
            },
            // Steeply down and left, whose last two pixels leave the pattern.
            7 => match (row, column) {
                (2, 3) => three(CORNER + 6),
                (3, 3) => three(CORNER + 7),
                _ if row % 2 == 0 => two(CORNER + 1 + column + row / 2),
                _ => three(CORNER + 2 + column + row / 2),
            },
            // Across and down.
            8 => match (2 * (3 - row) + column, column) {
                (step, _) if step >= 8 => three(step - 3),
                (step, _) if step % 2 == 0 => two(step / 2),
                (step, _) => three(step / 2 + 1),
            },
            // Across and up, as far as there are pixels on the left.
            _ => match 2 * row + column {
                step @ 0..=4 if step % 2 == 0 => (left(step / 2) + left(step / 2 + 1) + 1) >> 1,
                step @ 0..=4 => (left(step / 2) + 2 * left(step / 2 + 1) + left(step / 2 + 2) + 2) >> 2,
                5 => (left(2) + 3 * left(3) + 2) >> 2,
                _ => left(3),
            },
        }
    })
}

/// The light of a frame: whole macroblocks, with a row above and a column left of them that stand for what lies outside.
struct Light {
    pixels: Vec<u8>,
    stride: usize,
    /// The macroblocks across.
    across: usize,
}

impl Light {
    fn new(across: usize, down: usize) -> Self {
        let stride = across * MACRO + 1;
        let mut pixels = vec![LEFT; stride * (down * MACRO + 1)];
        pixels[..stride].fill(ABOVE);
        Self { pixels, stride, across }
    }

    /// The place of a pixel of a macroblock, or of the one before its first.
    fn at(&self, (column, row): (usize, usize), x: usize, y: usize) -> usize {
        (row * MACRO + y + 1) * self.stride + column * MACRO + x + 1
    }

    /// Foretells a whole macroblock (RFC 6386, 12.2 and 12.3).
    fn foretell(&mut self, place: (usize, usize), mode: u8) {
        let start = self.at(place, 0, 0);
        let stride = self.stride;
        let above: [u8; MACRO] = core::array::from_fn(|x| self.pixels[start - stride + x]);
        let left: [u8; MACRO] = core::array::from_fn(|y| self.pixels[start + y * stride - 1]);
        let corner = i32::from(self.pixels[start - stride - 1]);
        let sum = |side: &[u8; MACRO]| side.iter().map(|pixel| u32::from(*pixel)).sum::<u32>();
        // The mean of the sides that lie in the picture.
        let mean = match (place.0 > 0, place.1 > 0) {
            (true, true) => (sum(&above) + sum(&left) + 16) >> 5,
            (true, false) => (sum(&left) + 8) >> 4,
            (false, true) => (sum(&above) + 8) >> 4,
            (false, false) => 128,
        } as u8;
        for (y, left) in left.into_iter().enumerate() {
            let line = &mut self.pixels[start + y * stride..][..MACRO];
            match mode {
                DC => line.fill(mean),
                VERTICAL => line.copy_from_slice(&above),
                HORIZONTAL => line.fill(left),
                // True motion: the left pixel, changed as the row above changes from its corner on.
                _ => line.iter_mut().zip(above).for_each(|(pixel, above)| {
                    *pixel = (i32::from(left) + i32::from(above) - corner).clamp(0, 255) as u8;
                }),
            }
        }
    }

    /// The pixels around a subblock, from the lowest on its left to the last above and right of it.
    fn around(&self, place: (usize, usize), sub: usize) -> [i32; 13] {
        let (x, y) = (sub % SUB * SUB, sub / SUB * SUB);
        let (start, stride) = (self.at(place, x, y), self.stride);
        core::array::from_fn(|at| {
            i32::from(match at {
                0..4 => self.pixels[start + (3 - at) * stride - 1],
                // Right of the macroblock lies what stands above the next one, for each row of its subblocks.
                9.. if x + SUB == MACRO => match place {
                    (_, 0) => ABOVE,
                    (column, _) if column + 1 == self.across => self.pixels[self.at(place, MACRO - 1, 0) - stride],
                    _ => self.pixels[self.at(place, MACRO + at - 9, 0) - stride],
                },
                _ => self.pixels[start - stride + at - 5],
            })
        })
    }

    fn add(&mut self, start: usize, added: &[i32; 16]) {
        for (row, added) in added.as_chunks::<SUB>().0.iter().enumerate() {
            let line = &mut self.pixels[start + row * self.stride..][..SUB];
            line.iter_mut()
                .zip(added)
                .for_each(|(pixel, added)| *pixel = (i32::from(*pixel) + added).clamp(0, 255) as u8);
        }
    }

    /// Smooths the sixteen segments that cross an edge, which begins at a pixel; `along` is the way to the next segment and `over` the way across the edge (RFC 6386, 15.2 and 15.3).
    fn smooth(&mut self, start: usize, along: usize, over: usize, limits: &Limits, is_outer: bool) {
        let edge = limits.edge + if is_outer { 4 } else { 0 };
        for segment in 0..MACRO {
            let at = start + segment * along;
            let pixel = |step: usize| i32::from(self.pixels[at + step * over - 4 * over]);
            let [p3, p2, p1, p0, q0, q1, q2, q3] = core::array::from_fn(pixel);
            if (p0 - q0).abs() * 2 + (p1 - q1).abs() / 2 > edge {
                continue;
            }
            let is_rough = |limit: i32| (p1 - p0).abs() > limit || (q1 - q0).abs() > limit;
            let is_uneven = limits.inner.is_some_and(|inner| {
                is_rough(inner) || [(p3, p2), (p2, p1), (q3, q2), (q2, q1)].iter().any(|(a, b)| (a - b).abs() > inner)
            });
            if is_uneven {
                continue;
            }
            let is_simple = limits.inner.is_none() || is_rough(limits.rough);
            let signed = |value: i32| value.clamp(-128, 127);
            let outer = signed(p1 - q1);
            let mut set = |step: usize, value: i32| {
                self.pixels[at + step * over - 4 * over] = (signed(value - 128) + 128) as u8;
            };
            if is_outer && !is_simple {
                let weight = signed(outer + 3 * (q0 - p0));
                for (step, part) in [27, 18, 9].into_iter().enumerate() {
                    let change = signed((part * weight + 63) >> 7);
                    set(3 - step, [p0, p1, p2][step] + change);
                    set(4 + step, [q0, q1, q2][step] - change);
                }
                continue;
            }
            let weight = signed(if is_simple { outer } else { 0 } + 3 * (q0 - p0));
            let (after, before) = (signed(weight + 4) >> 3, signed(weight + 3) >> 3);
            set(3, p0 + before);
            set(4, q0 - after);
            if !is_simple {
                let change = (after + 1) >> 1;
                set(2, p1 + change);
                set(5, q1 - change);
            }
        }
    }
}

/// How unlike the pixels beside an edge may be for it to be smoothed: across it, among those on each side unless the smoothing is the simple one, and where they count as rough.
struct Limits {
    edge: i32,
    inner: Option<i32>,
    rough: i32,
}

impl Smoothing {
    /// The limits for a macroblock of a segment's level; none where it is not smoothed.
    fn limits(&self, level: i32, has_subblocks: bool) -> Option<Limits> {
        let level = level.clamp(0, MOST_LEVEL) + self.deltas[0] + if has_subblocks { self.deltas[1] } else { 0 };
        let level = level.clamp(0, MOST_LEVEL);
        if self.level == 0 || level == 0 {
            return None;
        }
        let inner = match self.sharpness {
            0 => level,
            sharp => (level >> if sharp > 4 { 2 } else { 1 }).min(9 - sharp),
        };
        let inner = inner.max(1);
        let rough = i32::from(level >= 15) + i32::from(level >= 40);
        Some(Limits { edge: 2 * level + inner, inner: (!self.is_simple).then_some(inner), rough })
    }
}

/// A WebP file's picture in gray: its width, its height and its pixels, a byte each, black at 0. One that is coded without loss is not read.
pub fn decode(file: &[u8]) -> Result<(usize, usize, Vec<u8>), Flaw> {
    if file.get(..4) != Some(CONTAINER) || file.get(8..HEAD) != Some(KIND) {
        return Err(Flaw);
    }
    let mut rest = &file[HEAD..];
    loop {
        let size = le32(rest, 4).ok_or(Flaw)? as usize;
        let body = &rest[CHUNK_HEAD..];
        if rest.starts_with(LOSSY) {
            // A file cut short shows what came of it.
            return frame(&body[..size.min(body.len())]);
        }
        // A chunk of an odd length has a byte more.
        rest = size.checked_add(size % 2).and_then(|size| body.get(size..)).ok_or(Flaw)?;
    }
}

/// The picture of a key frame (RFC 6386, 9 and 19).
fn frame(data: &[u8]) -> Result<(usize, usize, Vec<u8>), Flaw> {
    let tag = le32(data, 0).ok_or(Flaw)? & 0xFF_FFFF;
    let (width, height) = (le16(data, 6).ok_or(Flaw)? & SIDE, le16(data, 8).ok_or(Flaw)? & SIDE);
    let (width, height) = (usize::from(width), usize::from(height));
    if tag & 1 != 0 || data.get(3..6) != Some(START_CODE) || width == 0 || height == 0 {
        return Err(Flaw);
    }
    let (across, down) = (width.div_ceil(MACRO), height.div_ceil(MACRO));
    // A header may claim any size: a macroblock's modes take two bits at least.
    if across * down > data.len().saturating_mul(4).min(HELD_MOST / (MACRO * MACRO)) {
        return Err(Flaw);
    }
    let (modes, rest) = data[FRAME_HEAD..].split_at_checked((tag >> 5) as usize).ok_or(Flaw)?;
    let mut modes = Bools::new(modes);
    let header = Header::read(&mut modes);
    let mut partitions = partitions(rest, header.partitions)?;

    let mut light = Light::new(across, down);
    let mut limits: Vec<(Option<Limits>, bool)> = Vec::with_capacity(across * down);
    let mut above_modes = vec![0u8; across * SUB];
    let mut above_coded = vec![[false; EDGE]; across];
    for row in 0..down {
        let (mut left_modes, mut left_coded) = ([0u8; SUB], [false; EDGE]);
        let tokens = &mut partitions[row % header.partitions];
        for column in 0..across {
            let segment = header.segment_tree.map_or(0, |tree| modes.leaf(&SEGMENT_TREE, &tree, 0));
            let segment = usize::from(segment);
            let is_skipped = header.coded.is_some_and(|coded| modes.read(coded));
            let mode = modes.leaf(&MODE_TREE, &MODES, 0);
            let has_subblocks = mode == SUBBLOCKS;
            let above = &mut above_modes[column * SUB..][..SUB];
            let mut submodes = [0u8; 16];
            for (sub, submode) in submodes.iter_mut().enumerate() {
                let (x, y) = (sub % SUB, sub / SUB);
                *submode = match has_subblocks {
                    true => {
                        let likely = &SUBMODES[usize::from(above[x])][usize::from(left_modes[y])];
                        modes.leaf(&SUBMODE_TREE, likely, 0)
                    }
                    false => AS_SUBMODE[usize::from(mode)],
                };
                (above[x], left_modes[y]) = (*submode, *submode);
            }
            modes.leaf(&COLOUR_TREE, &COLOURS, 0);

            let mut blocks = [[0i16; 16]; 16];
            let mut edges = Edges { above: &mut above_coded[column], left: &mut left_coded };
            let is_coded = match is_skipped {
                true => edges.clear(has_subblocks),
                false => residue(tokens, &header, segment, has_subblocks, &mut edges, &mut blocks),
            };

            let place = (column, row);
            if !has_subblocks {
                light.foretell(place, mode);
            }
            for (sub, block) in blocks.iter().enumerate() {
                let start = light.at(place, sub % SUB * SUB, sub / SUB * SUB);
                if has_subblocks {
                    let foretold = foretell(submodes[sub], &light.around(place, sub));
                    for (y, foretold) in foretold.as_chunks::<SUB>().0.iter().enumerate() {
                        let line = &mut light.pixels[start + y * light.stride..][..SUB];
                        line.iter_mut().zip(foretold).for_each(|(pixel, value)| *pixel = *value as u8);
                    }
                }
                if *block != [0; 16] {
                    light.add(start, &inverse(block));
                }
            }
            let smoothed = header.smoothing.limits(header.levels[segment], has_subblocks);
            limits.push((smoothed, has_subblocks || is_coded));
        }
    }
    // Every macroblock is foretold from pixels that are not smoothed yet, so the edges come last.
    for (place, (limits, is_inner)) in limits.iter().enumerate() {
        let Some(limits) = limits else { continue };
        let (place, stride) = ((place % across, place / across), light.stride);
        let inner = if *is_inner { SUB } else { MACRO };
        for x in (0..MACRO).step_by(inner).filter(|x| *x > 0 || place.0 > 0) {
            light.smooth(light.at(place, x, 0), stride, 1, limits, x == 0);
        }
        for y in (0..MACRO).step_by(inner).filter(|y| *y > 0 || place.1 > 0) {
            light.smooth(light.at(place, 0, y), 1, stride, limits, y == 0);
        }
    }
    // The light of video runs from 16 to 235.
    let gray = |pixel: &u8| ((298 * (i32::from(*pixel) - 16) + 128) >> 8).clamp(0, 255) as u8;
    let lines = light.pixels.chunks_exact(light.stride).skip(1).take(height);
    Ok((width, height, lines.flat_map(|line| line[1..=width].iter().map(gray)).collect()))
}

/// The partitions that hold the tokens, whose sizes but the last's stand before them (RFC 6386, 9.5).
fn partitions(data: &[u8], count: usize) -> Result<Vec<Bools<'_>>, Flaw> {
    let (sizes, mut rest) = data.split_at_checked(3 * (count - 1)).ok_or(Flaw)?;
    let mut partitions = Vec::with_capacity(count);
    for [low, middle, high] in sizes.as_chunks().0 {
        let size = usize::from(*low) | usize::from(*middle) << 8 | usize::from(*high) << 16;
        let (partition, after) = rest.split_at(size.min(rest.len()));
        partitions.push(Bools::new(partition));
        rest = after;
    }
    partitions.push(Bools::new(rest));
    Ok(partitions)
}

/// Which blocks held coefficients along the lower edge of the macroblock above and the right edge of the one on the left.
struct Edges<'a> {
    above: &'a mut [bool; EDGE],
    left: &'a mut [bool; EDGE],
}

impl Edges<'_> {
    fn context(&self, x: usize, y: usize) -> usize {
        usize::from(self.above[x]) + usize::from(self.left[y])
    }

    fn set(&mut self, x: usize, y: usize, is_coded: bool) -> bool {
        (self.above[x], self.left[y]) = (is_coded, is_coded);
        is_coded
    }

    /// Notes a macroblock without coefficients; the means of one foretold by subblocks stay as the last that had any left them.
    fn clear(&mut self, has_subblocks: bool) -> bool {
        let count = if has_subblocks { EDGE_MEANS } else { EDGE };
        self.above[..count].fill(false);
        self.left[..count].fill(false);
        false
    }
}

/// Reads a macroblock's coefficients into the blocks of its light, past those of its colours; tells whether there were any (RFC 6386, 13).
fn residue(
    bools: &mut Bools,
    header: &Header,
    segment: usize,
    has_subblocks: bool,
    edges: &mut Edges,
    blocks: &mut [Block; 16],
) -> bool {
    let factors = header.factors[segment];
    let (mut is_coded, mut first) = (false, [0i16; 16]);
    if !has_subblocks {
        let context = edges.context(EDGE_MEANS, EDGE_MEANS);
        let mut block = [0i16; 16];
        let has_any = coefficients(bools, &header.tokens[MEANS], context, 0, factors.means, &mut block);
        is_coded |= edges.set(EDGE_MEANS, EDGE_MEANS, has_any);
        first = means(&block);
    }
    let (plane, from) = if has_subblocks { (WHOLE, 0) } else { (AFTER_MEANS, 1) };
    for (sub, block) in blocks.iter_mut().enumerate() {
        let (x, y) = (sub % SUB, sub / SUB);
        block[0] = first[sub];
        let has_any = coefficients(bools, &header.tokens[plane], edges.context(x, y), from, factors.light, block);
        is_coded |= edges.set(x, y, has_any);
    }
    for sub in 0..8 {
        // Each colour has four blocks, whose edges follow those of the light.
        let side = SUB + sub / 4 * 2;
        let (x, y) = (side + sub % 2, side + sub % 4 / 2);
        let mut aside = [0i16; 16];
        let has_any = coefficients(bools, &header.tokens[COLOUR], edges.context(x, y), 0, [1, 1], &mut aside);
        is_coded |= edges.set(x, y, has_any);
    }
    is_coded
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! picture {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../assets/pictures/", $name, ".webp")),
                include_bytes!(concat!("../../assets/pictures/", $name, ".gray")),
            )
        };
    }

    const WIDTH: usize = 72;
    const HEIGHT: usize = 52;
    /// One scene at a high and at a low quality, and with a transparency, which is not read, in gray as libwebp decodes it.
    const PICTURES: [(&str, &[u8], &[u8]); 3] =
        [picture!("lossy_fine"), picture!("lossy_coarse"), picture!("lossy_clear")];

    #[test]
    fn picture_is_the_reference() {
        for (name, file, gray) in PICTURES {
            let (width, height, pixels) = decode(file).expect(name);
            assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
            let most = pixels.iter().zip(gray).map(|(one, other)| one.abs_diff(*other)).max();
            assert!(most <= Some(1), "{name}: {most:?} apart at most, by the rounding of the gray");
        }
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        let (_, file, _) = PICTURES[0];
        assert_eq!(decode(b"not a picture"), Err(Flaw), "another kind of file");
        assert_eq!(decode(&file[..HEAD]), Err(Flaw), "a container without a picture");
        assert_eq!(decode(&file[..24]), Err(Flaw), "a file cut before its picture begins");
        let after = |size: u32| {
            let chunk = [&b"JUNK"[..], &size.to_le_bytes(), &[0; 4]].concat();
            decode(&[&file[..HEAD], &chunk, &file[HEAD..]].concat()).is_ok()
        };
        assert_eq!(
            [4, 3, 5, u32::MAX - 1, u32::MAX].map(after),
            [true, true, false, false, false],
            "a chunk before it"
        );
        let mut vast = file.to_vec();
        vast[26..30].fill(0xFF);
        assert_eq!(decode(&vast), Err(Flaw), "16383 by 16383 pixels in a thousand bytes");
        vast.resize(1 << 20, 0);
        vast[16..20].copy_from_slice(&(1u32 << 20).to_le_bytes());
        assert_eq!(decode(&vast), Err(Flaw), "nor are as many held of a file that is long enough for them");
    }

    #[test]
    fn damaged_files_end() {
        for (name, file, _) in PICTURES {
            let cut = decode(&file[..file.len() * 3 / 4]);
            assert!(cut.is_ok_and(|(width, height, _)| (width, height) == (WIDTH, HEIGHT)), "{name} cut short");
            let mut bent = file.to_vec();
            for at in HEAD..file.len() {
                bent[at] ^= 1 << (at % 8);
                let _ = decode(&bent);
                bent[at] ^= 1 << (at % 8);
            }
        }
    }
}
