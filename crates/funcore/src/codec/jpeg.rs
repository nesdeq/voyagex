use alloc::vec;
use alloc::vec::Vec;

use crate::codec::bytes::be16;
use crate::codec::{Flaw, HELD_MOST};

const MARKER: u8 = 0xFF;
const START_OF_IMAGE: u8 = 0xD8;
const END_OF_IMAGE: u8 = 0xD9;
const BASELINE: u8 = 0xC0;
const SEQUENTIAL: u8 = 0xC1;
const PROGRESSIVE: u8 = 0xC2;
const HUFFMAN_TABLES: u8 = 0xC4;
const LAST_FRAME: u8 = 0xCF;
const RESTART_FIRST: u8 = 0xD0;
const RESTART_LAST: u8 = 0xD7;
const START_OF_SCAN: u8 = 0xDA;
const QUANT_TABLES: u8 = 0xDB;
const RESTART_INTERVAL: u8 = 0xDD;
/// A marker that stands alone, without a length (ITU T.81, table B.1).
const TEMPORARY: u8 = 0x01;
const BLOCK: usize = 8;
const COEFFICIENTS: usize = BLOCK * BLOCK;
/// The most blocks a unit holds of a component across or down (ITU T.81, B.2.2).
const SAMPLINGS: usize = 4;
/// The longest side of a unit, which is read whole however little of it the picture shows.
pub const UNIT: usize = SAMPLINGS * BLOCK;
#[rustfmt::skip]
const ZIGZAG: [u8; COEFFICIENTS] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// The samples a block's side can be decoded to.
const SCALES: [usize; 4] = [1, 2, 4, BLOCK];
/// The most pixels a file holds for each of its bytes: a block takes at least a bit.
pub const DENSEST: usize = COEFFICIENTS * u8::BITS as usize;
const TABLES: usize = 4;
const LONGEST_CODE: usize = 16;
const FAST_BITS: u32 = 9;
/// The bits one read takes at most: a code or a value.
const READ_MOST: u32 = 16;
const ZERO_RUN: usize = 15;
/// The lowest bit a scan may end its values at (ITU T.81, table B.3).
const LOWEST_MOST: u32 = 13;
const LEVEL_SHIFT: i64 = 128;
/// The cosines of 0 to 8 sixteenths of a half turn, times 4096.
const COSINES: [i64; 9] = [4096, 4017, 3784, 3406, 2896, 2276, 1567, 799, 0];
const COSINE_BITS: u32 = 12;
const ROOT_HALF: i64 = 2896;

const fn cosine(sixteenths: usize) -> i64 {
    match sixteenths % 32 {
        turn @ 0..=8 => COSINES[turn],
        turn @ 9..=16 => -COSINES[16 - turn],
        turn @ 17..=24 => -COSINES[turn - 16],
        turn => COSINES[32 - turn],
    }
}

/// The weight of each of a side's lowest frequencies at each of its samples, for a side of this many samples.
const fn weights(count: usize) -> [[i64; BLOCK]; BLOCK] {
    let mut weights = [[0; BLOCK]; BLOCK];
    let step = BLOCK / count;
    let mut frequency = 0;
    while frequency < count {
        let mut place = 0;
        while place < count {
            weights[frequency][place] =
                if frequency == 0 { ROOT_HALF } else { cosine((2 * place + 1) * frequency * step) };
            place += 1;
        }
        frequency += 1;
    }
    weights
}

const WEIGHTS: [[[i64; BLOCK]; BLOCK]; SCALES.len()] =
    [weights(SCALES[0]), weights(SCALES[1]), weights(SCALES[2]), weights(SCALES[3])];

/// A Huffman code: a table for its short codes, and for the long ones the largest code of each length.
struct Huffman {
    fast: [u16; 1 << FAST_BITS],
    largest: [i32; LONGEST_CODE + 1],
    offset: [i32; LONGEST_CODE + 1],
    symbols: Vec<u8>,
}

impl Huffman {
    fn new(counts: &[u8], symbols: &[u8]) -> Result<Self, Flaw> {
        let mut table = Self {
            fast: [0; 1 << FAST_BITS],
            largest: [-1; LONGEST_CODE + 1],
            offset: [0; LONGEST_CODE + 1],
            symbols: symbols.to_vec(),
        };
        let (mut code, mut place) = (0u32, 0usize);
        for length in 1..=LONGEST_CODE {
            let count = usize::from(counts[length - 1]);
            if code + count as u32 > 1 << length {
                return Err(Flaw);
            }
            table.offset[length] = place as i32 - code as i32;
            for symbol in &symbols[place..place + count] {
                if length as u32 <= FAST_BITS {
                    let first = (code << (FAST_BITS - length as u32)) as usize;
                    table.fast[first..first + (1 << (FAST_BITS - length as u32))]
                        .fill(u16::from(*symbol) << 8 | length as u16);
                }
                code += 1;
            }
            if count > 0 {
                table.largest[length] = code as i32 - 1;
            }
            place += count;
            code <<= 1;
        }
        Ok(table)
    }
}

/// A scan's bits, the first of each byte highest; past the scan's end they are zeroes.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u64,
    count: u32,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            let byte = match self.data.get(self.at) {
                Some(&MARKER) if self.data.get(self.at + 1) == Some(&0) => {
                    self.at += 2;
                    MARKER
                }
                Some(&MARKER) | None => 0,
                Some(&byte) => {
                    self.at += 1;
                    byte
                }
            };
            self.hold |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    fn peek(&mut self, bits: u32) -> u32 {
        if self.count < READ_MOST {
            self.fill();
        }
        (self.hold >> (64 - bits)) as u32
    }

    fn consume(&mut self, bits: u32) {
        self.hold <<= bits;
        self.count -= bits;
    }

    /// The next bits as a number, at most 16 of them.
    fn take(&mut self, bits: u32) -> i32 {
        if bits == 0 {
            return 0;
        }
        let taken = self.peek(bits) as i32;
        self.consume(bits);
        taken
    }

    fn symbol(&mut self, table: &Huffman) -> Result<u8, Flaw> {
        let entry = table.fast[self.peek(FAST_BITS) as usize];
        if entry & 0xFF != 0 {
            self.consume(u32::from(entry & 0xFF));
            return Ok((entry >> 8) as u8);
        }
        for length in FAST_BITS as usize + 1..=LONGEST_CODE {
            let code = self.peek(length as u32) as i32;
            if code <= table.largest[length] {
                self.consume(length as u32);
                return table.symbols.get((code + table.offset[length]) as usize).copied().ok_or(Flaw);
            }
        }
        Err(Flaw)
    }

    /// A value of this many bits, whose first bit tells its sign (ITU T.81, F.2.2.1).
    fn value(&mut self, size: u32) -> i32 {
        let bits = self.take(size);
        if size > 0 && bits < 1 << (size - 1) { bits - (1 << size) + 1 } else { bits }
    }

    fn restart(&mut self) -> Result<(), Flaw> {
        (self.hold, self.count) = (0, 0);
        match self.data.get(self.at..self.at + 2) {
            Some([MARKER, RESTART_FIRST..=RESTART_LAST]) => {
                self.at += 2;
                Ok(())
            }
            Some(_) => Err(Flaw),
            // A file cut short has zeroes for the rest.
            None => Ok(()),
        }
    }
}

struct Component {
    id: u8,
    /// How many blocks of it a unit holds across and down.
    across: usize,
    down: usize,
    quant: usize,
}

/// A picture's frame, and the coefficients of its first component, each block's in the order of its rows.
struct Frame {
    width: usize,
    height: usize,
    components: Vec<Component>,
    /// The units across and down.
    units: (usize, usize),
    coefficients: Vec<i16>,
    /// The lowest bit a scan has brought of each coefficient, in the order they are coded; none where none has.
    lowest: [Option<u32>; COEFFICIENTS],
}

impl Frame {
    /// The first component's blocks across, in whole units.
    fn stride(&self) -> usize {
        self.units.0 * self.components[0].across
    }
}

/// A scan's header: which components it codes with which tables, and which bits of which coefficients.
struct Scan<'a> {
    /// Each component's place in the frame with its tables for the first coefficient and for the others.
    parts: Vec<(usize, Option<&'a Huffman>, Option<&'a Huffman>)>,
    first: usize,
    last: usize,
    /// The bit the scan's values end at, and whether bits above it came in an earlier scan.
    low: u32,
    is_refining: bool,
}

/// What a scan carries from block to block.
#[derive(Default)]
struct Carried {
    predictions: [i32; TABLES],
    /// The blocks to come whose coefficients of the scan are all as they stand.
    ended: i32,
}

impl Scan<'_> {
    /// Reads a block's part of the scan into its coefficients.
    fn block(&self, bits: &mut Bits, part: usize, carried: &mut Carried, block: &mut [i16]) -> Result<(), Flaw> {
        let (index, dc, ac) = self.parts[part];
        if self.first == 0 {
            if self.is_refining {
                block[0] |= (bits.take(1) << self.low) as i16;
            } else {
                let size = u32::from(bits.symbol(dc.ok_or(Flaw)?)?);
                if size > READ_MOST {
                    return Err(Flaw);
                }
                let prediction = &mut carried.predictions[index];
                // A damaged file's differences may add up past a word: they wrap, and the picture is wrong where they did.
                *prediction = prediction.wrapping_add(bits.value(size));
                block[0] = prediction.wrapping_shl(self.low) as i16;
            }
        }
        if self.last == 0 {
            return Ok(());
        }
        let (ac, from) = (ac.ok_or(Flaw)?, self.first.max(1));
        match self.is_refining {
            true => self.refine(bits, ac, from, carried, block),
            false => self.begin(bits, ac, from, carried, block),
        }
    }

    /// The first bits of a block's coefficients (ITU T.81, G.1.2.2).
    fn begin(
        &self,
        bits: &mut Bits,
        table: &Huffman,
        from: usize,
        carried: &mut Carried,
        block: &mut [i16],
    ) -> Result<(), Flaw> {
        if carried.ended > 0 {
            carried.ended -= 1;
            return Ok(());
        }
        let mut at = from;
        while at <= self.last {
            let symbol = bits.symbol(table)?;
            let (run, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
            if size == 0 && run < ZERO_RUN {
                carried.ended = (1 << run) - 1 + bits.take(run as u32);
                break;
            }
            at += run;
            if size > 0 {
                let place = usize::from(*ZIGZAG.get(at).ok_or(Flaw)?);
                block[place] = (bits.value(size) << self.low) as i16;
            }
            at += 1;
        }
        Ok(())
    }

    /// One more bit of a block's coefficients (ITU T.81, G.1.2.3).
    fn refine(
        &self,
        bits: &mut Bits,
        table: &Huffman,
        from: usize,
        carried: &mut Carried,
        block: &mut [i16],
    ) -> Result<(), Flaw> {
        let bit = 1i16 << self.low;
        let correct = |bits: &mut Bits, coefficient: &mut i16| {
            if bits.take(1) == 1 && *coefficient & bit == 0 {
                *coefficient = coefficient.wrapping_add(if *coefficient > 0 { bit } else { -bit });
            }
        };
        let mut at = from;
        if carried.ended == 0 {
            while at <= self.last {
                let symbol = bits.symbol(table)?;
                let (mut run, size) = (usize::from(symbol >> 4), symbol & 15);
                let fresh = match size {
                    0 if run < ZERO_RUN => {
                        carried.ended = (1 << run) + bits.take(run as u32);
                        break;
                    }
                    0 => 0,
                    1 => {
                        if bits.take(1) == 1 {
                            bit
                        } else {
                            -bit
                        }
                    }
                    _ => return Err(Flaw),
                };
                while at <= self.last {
                    let coefficient = &mut block[usize::from(ZIGZAG[at])];
                    at += 1;
                    if *coefficient != 0 {
                        correct(bits, coefficient);
                    } else if run == 0 {
                        *coefficient = fresh;
                        break;
                    } else {
                        run -= 1;
                    }
                }
            }
        }
        if carried.ended > 0 {
            carried.ended -= 1;
            for place in &ZIGZAG[at..=self.last] {
                let coefficient = &mut block[usize::from(*place)];
                if *coefficient != 0 {
                    correct(bits, coefficient);
                }
            }
        }
        Ok(())
    }

    /// Reads the scan's data into the frame's coefficients; returns how many bytes of the data were read.
    fn read(&self, frame: &mut Frame, restart: usize, data: &[u8]) -> Result<usize, Flaw> {
        // A scan is read only for new bits of the first component, so that no file of many scans asks for endless work.
        let lowest = &mut frame.lowest[self.first..=self.last];
        let is_new = lowest.iter().all(|lowest| lowest.is_none_or(|lowest| self.low < lowest));
        if !is_new || self.parts.iter().all(|(index, _, _)| *index != 0) {
            return Ok(0);
        }
        lowest.fill(Some(self.low));
        let mut bits = Bits { data, at: 0, hold: 0, count: 0 };
        let mut carried = Carried::default();
        let mut until_restart = restart;
        let mut renew = |bits: &mut Bits, carried: &mut Carried| -> Result<(), Flaw> {
            if restart > 0 && until_restart == 0 {
                bits.restart()?;
                (*carried, until_restart) = (Carried::default(), restart);
            }
            until_restart = until_restart.saturating_sub(1);
            Ok(())
        };
        let stride = frame.stride();
        let mut aside = [0i16; COEFFICIENTS];
        if self.parts.len() == 1 {
            // A scan of one component codes its own blocks alone, without those that only fill up the last units.
            let across = frame.width.div_ceil(BLOCK);
            for row in 0..frame.height.div_ceil(BLOCK) {
                for column in 0..across {
                    renew(&mut bits, &mut carried)?;
                    let start = (row * stride + column) * COEFFICIENTS;
                    self.block(&mut bits, 0, &mut carried, &mut frame.coefficients[start..start + COEFFICIENTS])?;
                }
            }
            return Ok(bits.at);
        }
        if self.first > 0 {
            return Err(Flaw);
        }
        for unit_row in 0..frame.units.1 {
            for unit in 0..frame.units.0 {
                renew(&mut bits, &mut carried)?;
                for (part, (index, _, _)) in self.parts.iter().enumerate() {
                    let (across, down) = (frame.components[*index].across, frame.components[*index].down);
                    for block_row in 0..down {
                        for block_column in 0..across {
                            let block = match index {
                                0 => {
                                    let (row, column) = (unit_row * down + block_row, unit * across + block_column);
                                    let start = (row * stride + column) * COEFFICIENTS;
                                    &mut frame.coefficients[start..start + COEFFICIENTS]
                                }
                                _ => &mut aside[..],
                            };
                            self.block(&mut bits, part, &mut carried, block)?;
                        }
                    }
                }
            }
        }
        Ok(bits.at)
    }
}

/// The tables a file has defined so far.
struct Tables {
    quant: [[u16; COEFFICIENTS]; TABLES],
    dc: [Option<Huffman>; TABLES],
    ac: [Option<Huffman>; TABLES],
    restart: usize,
}

impl Tables {
    fn read_quantisers(&mut self, mut body: &[u8]) -> Result<(), Flaw> {
        while let Some((&kind, rest)) = body.split_first() {
            let bytes = if kind >> 4 == 0 { 1 } else { 2 };
            let (values, rest) = rest.split_at_checked(COEFFICIENTS * bytes).ok_or(Flaw)?;
            let table = self.quant.get_mut(usize::from(kind & 15)).ok_or(Flaw)?;
            for (quantiser, value) in table.iter_mut().zip(values.chunks(bytes)) {
                *quantiser = value.iter().fold(0, |whole, byte| whole << 8 | u16::from(*byte));
            }
            body = rest;
        }
        Ok(())
    }

    fn read_huffman(&mut self, mut body: &[u8]) -> Result<(), Flaw> {
        while let Some((&kind, rest)) = body.split_first() {
            let (counts, rest) = rest.split_at_checked(LONGEST_CODE).ok_or(Flaw)?;
            let total: usize = counts.iter().map(|&count| usize::from(count)).sum();
            let (symbols, rest) = rest.split_at_checked(total).ok_or(Flaw)?;
            let tables = if kind >> 4 == 0 { &mut self.dc } else { &mut self.ac };
            *tables.get_mut(usize::from(kind & 15)).ok_or(Flaw)? = Some(Huffman::new(counts, symbols)?);
            body = rest;
        }
        Ok(())
    }

    fn scan(&self, frame: &Frame, body: &[u8]) -> Result<Scan<'_>, Flaw> {
        let count = usize::from(*body.first().ok_or(Flaw)?);
        let (named, rest) = body[1..].split_at_checked(2 * count).ok_or(Flaw)?;
        let &[first, last, bits] = rest else { return Err(Flaw) };
        let mut parts: Vec<(usize, _, _)> = Vec::new();
        for part in named.chunks(2) {
            // Some files give their components one id: they are told by their order, and none is coded twice.
            let is_left = |index: &usize| parts.iter().all(|(taken, _, _)| taken != index);
            let mut meant = (0..frame.components.len()).filter(|index| frame.components[*index].id == part[0]);
            let index = meant.find(is_left).ok_or(Flaw)?;
            parts.push((index, table(&self.dc, part[1] >> 4), table(&self.ac, part[1] & 15)));
        }
        let (first, last, low) = (usize::from(first), usize::from(last), u32::from(bits & 15));
        if parts.is_empty() || first > last || last >= COEFFICIENTS || low > LOWEST_MOST {
            return Err(Flaw);
        }
        Ok(Scan { parts, first, last, low, is_refining: bits >> 4 != 0 })
    }
}

fn table(tables: &[Option<Huffman>; TABLES], at: u8) -> Option<&Huffman> {
    tables.get(usize::from(at))?.as_ref()
}

fn frame(body: &[u8], file_bytes: usize) -> Result<Frame, Flaw> {
    let (&[precision, _, _, _, _, count], parts) = body.split_first_chunk().ok_or(Flaw)?;
    let (height, width) = (usize::from(be16(body, 1).ok_or(Flaw)?), usize::from(be16(body, 3).ok_or(Flaw)?));
    // A picture of one component is gray, one of three is light and two colours; four are inks, which this reader does not mix.
    if precision != 8 || width == 0 || height == 0 || (count != 1 && count != 3) {
        return Err(Flaw);
    }
    let mut components = Vec::new();
    for part in parts.get(..3 * usize::from(count)).ok_or(Flaw)?.chunks(3) {
        let (across, down) = (usize::from(part[1] >> 4), usize::from(part[1] & 15));
        if [across, down].iter().any(|count| !(1..=SAMPLINGS).contains(count)) || usize::from(part[2]) >= TABLES {
            return Err(Flaw);
        }
        components.push(Component { id: part[0], across, down, quant: usize::from(part[2]) });
    }
    if count == 1 {
        (components[0].across, components[0].down) = (1, 1);
    }
    let (across, down) = (components[0].across, components[0].down);
    // The first component is the light, and no file samples its colours more finely.
    if components.iter().any(|component| component.across > across || component.down > down) {
        return Err(Flaw);
    }
    let units = (width.div_ceil(BLOCK * across), height.div_ceil(BLOCK * down));
    let blocks = units.0 * across * units.1 * down;
    // A header may claim any size, whatever the file has bytes for.
    let most = file_bytes.saturating_mul(DENSEST / COEFFICIENTS).min(HELD_MOST / size_of::<[i16; COEFFICIENTS]>());
    if blocks > most {
        return Err(Flaw);
    }
    let (coefficients, lowest) = (vec![0; blocks * COEFFICIENTS], [None; COEFFICIENTS]);
    Ok(Frame { width, height, components, units, coefficients, lowest })
}

/// Where the next marker stands in coded data, from a place on: an FF that neither a zero nor a restart follows.
fn next_marker(bytes: &[u8], from: usize) -> usize {
    let is_marker = |pair: &[u8]| pair[0] == MARKER && !matches!(pair[1], 0 | MARKER | RESTART_FIRST..=RESTART_LAST);
    bytes.get(from..).and_then(|rest| rest.windows(2).position(is_marker)).map_or(bytes.len(), |found| from + found)
}

/// A block's samples from its coefficients, `count` to a side, in the first `count` places of each row of eight.
fn inverse(block: &[i32; COEFFICIENTS], count: usize, samples: &mut [u8; COEFFICIENTS]) {
    let weight = &WEIGHTS[count.trailing_zeros() as usize];
    let shift = 2 * COSINE_BITS + 2;
    let sample = |sum: i64| (((sum + (1 << (shift - 1))) >> shift) + LEVEL_SHIFT).clamp(0, 255) as u8;
    let lines: [bool; BLOCK] =
        core::array::from_fn(|v| v < count && block[v * BLOCK..v * BLOCK + count] != [0; BLOCK][..count]);
    if lines[1..].iter().all(|line| !line) && block[1..count].iter().all(|&coefficient| coefficient == 0) {
        // Only the first coefficient: the block is one level throughout.
        let flat = sample(i64::from(block[0]) * ROOT_HALF * ROOT_HALF);
        samples.chunks_mut(BLOCK).take(count).for_each(|line| line[..count].fill(flat));
        return;
    }
    let mut half = [0i64; COEFFICIENTS];
    for v in (0..count).filter(|&v| lines[v]) {
        let coefficients = &block[v * BLOCK..v * BLOCK + count];
        for x in 0..count {
            half[v * BLOCK + x] =
                coefficients.iter().zip(weight).map(|(&coefficient, by)| i64::from(coefficient) * by[x]).sum();
        }
    }
    for y in 0..count {
        for x in 0..count {
            let sum: i64 = (0..count).filter(|&v| lines[v]).map(|v| half[v * BLOCK + x] * weight[v][y]).sum();
            samples[y * BLOCK + x] = sample(sum);
        }
    }
}

/// The frame's picture from its coefficients, `count` samples to a block's side.
fn picture(frame: &Frame, quant: &[u16; COEFFICIENTS], count: usize) -> (usize, usize, Vec<u8>) {
    let (width, height) = ((frame.width * count).div_ceil(BLOCK), (frame.height * count).div_ceil(BLOCK));
    let mut pixels = vec![0; width * height];
    let (mut block, mut samples) = ([0i32; COEFFICIENTS], [0u8; COEFFICIENTS]);
    for (at, coefficients) in frame.coefficients.chunks(COEFFICIENTS).enumerate() {
        let (left, top) = (at % frame.stride() * count, at / frame.stride() * count);
        if left >= width || top >= height {
            continue;
        }
        for (coded, place) in ZIGZAG.iter().enumerate() {
            let place = usize::from(*place);
            block[place] = i32::from(coefficients[place]) * i32::from(quant[coded]);
        }
        inverse(&block, count, &mut samples);
        let seen = count.min(width - left);
        for (line, values) in samples.chunks(BLOCK).take(count.min(height - top)).enumerate() {
            let start = (top + line) * width + left;
            pixels[start..start + seen].copy_from_slice(&values[..seen]);
        }
    }
    (width, height, pixels)
}

/// A JPEG file's picture in gray: its width, its height and its pixels, a byte each, black at 0. Baseline, sequential and progressive files are read. A picture wider than `least_width` comes at the smallest of an eighth, a quarter, a half or the whole of its size that is still as wide. The gray is the file's first component: the light of every file but one kept as red, green and blue.
pub fn decode(file: &[u8], least_width: usize) -> Result<(usize, usize, Vec<u8>), Flaw> {
    if file.get(..2) != Some(&[MARKER, START_OF_IMAGE]) {
        return Err(Flaw);
    }
    let mut tables = Tables {
        quant: [[0; COEFFICIENTS]; TABLES],
        dc: [const { None }; TABLES],
        ac: [const { None }; TABLES],
        restart: 0,
    };
    let mut read: Option<Frame> = None;
    let mut scans = 0;
    let mut at = 2;
    // A file cut short shows what came of it.
    while let Some(&[lead, marker]) = file.get(at..at + 2).and_then(|pair| pair.first_chunk()) {
        if lead != MARKER {
            return Err(Flaw);
        }
        // A marker may follow bytes that fill up to it (ITU T.81, B.1.1.2).
        if marker == MARKER {
            at += 1;
            continue;
        }
        at += 2;
        if matches!(marker, TEMPORARY | RESTART_FIRST..=RESTART_LAST) {
            continue;
        }
        if marker == END_OF_IMAGE {
            break;
        }
        let Some(length) = be16(file, at).map(usize::from) else { break };
        let Some(body) = file.get(at + 2..at + length) else { break };
        at += length;
        match marker {
            BASELINE | SEQUENTIAL | PROGRESSIVE if read.is_none() => read = Some(frame(body, file.len())?),
            HUFFMAN_TABLES => tables.read_huffman(body)?,
            // Every other frame: lossless, layered or coded by arithmetic.
            BASELINE..=LAST_FRAME => return Err(Flaw),
            QUANT_TABLES => tables.read_quantisers(body)?,
            RESTART_INTERVAL => tables.restart = usize::from(be16(body, 0).ok_or(Flaw)?),
            START_OF_SCAN => {
                let frame = read.as_mut().ok_or(Flaw)?;
                let used = tables.scan(frame, body)?.read(frame, tables.restart, &file[at..])?;
                at = next_marker(file, at + used);
                scans += 1;
            }
            _ => {}
        }
    }
    let frame = read.filter(|_| scans > 0).ok_or(Flaw)?;
    let least = least_width.saturating_mul(BLOCK);
    let count = SCALES.into_iter().find(|count| frame.width * count >= least).unwrap_or(BLOCK);
    Ok(picture(&frame, &tables.quant[frame.components[0].quant], count))
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! picture {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../assets/pictures/", $name, ".jpg")),
                include_bytes!(concat!("../../assets/pictures/", $name, ".gray")),
            )
        };
    }

    const WIDTH: usize = 72;
    const HEIGHT: usize = 52;
    /// One scene as files of each kind, each with its gray as libjpeg decodes it.
    const PICTURES: [(&str, &[u8], &[u8]); 6] = [
        picture!("baseline_420"),
        picture!("baseline_444"),
        picture!("baseline_restarts"),
        picture!("progressive_420"),
        picture!("progressive_restarts"),
        picture!("progressive_gray"),
    ];

    /// How far two pictures lie apart: hundredths of a gray on average, and the most at any pixel.
    fn distance(actual: &[u8], expected: &[u8]) -> (u32, u8) {
        assert_eq!(actual.len(), expected.len());
        let apart = || actual.iter().zip(expected).map(|(one, other)| one.abs_diff(*other));
        (apart().map(u32::from).sum::<u32>() * 100 / actual.len() as u32, apart().max().unwrap_or(0))
    }

    /// A picture of the scene's size at a smaller one, each pixel the mean of what it covers.
    fn smaller(gray: &[u8], width: usize, height: usize) -> Vec<u8> {
        let mean = |pixel: usize| {
            let rows = (pixel / width) * HEIGHT / height..((pixel / width + 1) * HEIGHT).div_ceil(height).min(HEIGHT);
            let columns = (pixel % width) * WIDTH / width..((pixel % width + 1) * WIDTH).div_ceil(width).min(WIDTH);
            let sum: u32 =
                rows.clone().flat_map(|y| columns.clone().map(move |x| u32::from(gray[y * WIDTH + x]))).sum();
            (sum / (rows.len() * columns.len()) as u32) as u8
        };
        (0..width * height).map(mean).collect()
    }

    #[test]
    fn whole_size_is_the_reference() {
        for (name, file, gray) in PICTURES {
            let (width, height, pixels) = decode(file, WIDTH).expect(name);
            assert_eq!((width, height), (WIDTH, HEIGHT), "{name}");
            let (mean, most) = distance(&pixels, gray);
            assert!(mean <= 60 && most <= 3, "{name}: {mean} hundredths apart on average, {most} at most");
        }
    }

    #[test]
    fn smaller_sizes_are_the_mean() {
        for (name, file, gray) in PICTURES {
            // The smaller a size, the more of the scene's edges a pixel's lowest frequencies miss.
            for (least, width, height, near) in [(37, 72, 52, 60), (36, 36, 26, 300), (18, 18, 13, 600), (9, 9, 7, 900)]
            {
                let (wide, high, pixels) = decode(file, least).expect(name);
                assert_eq!((wide, high), (width, height), "{name}: the smallest size that is {least} wide");
                let (mean, most) = distance(&pixels, &smaller(gray, width, height));
                assert!(mean <= near && most <= 70, "{name} at {width}: {mean} hundredths apart, {most} at most");
            }
            assert_eq!(decode(file, 10).map(|(wide, _, _)| wide), Ok(18), "{name}: no size narrower than asked for");
        }
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        let (_, file, _) = PICTURES[0];
        assert_eq!(decode(b"not a picture", WIDTH), Err(Flaw), "another kind of file");
        assert_eq!(decode(&[], WIDTH), Err(Flaw), "no file");
        assert_eq!(decode(&file[..0x100], WIDTH), Err(Flaw), "a file cut before its picture begins");
        let frame = file.windows(2).position(|pair| pair == [MARKER, BASELINE]).expect("a frame");
        let mut vast = file.to_vec();
        vast[frame + 5..frame + 9].fill(0xFF);
        assert_eq!(decode(&vast, WIDTH), Err(Flaw), "65535 by 65535 pixels in two thousand bytes");
        vast.resize(9 << 20, 0);
        assert_eq!(decode(&vast, WIDTH), Err(Flaw), "nor are as many held of a file that is long enough for them");
        let filled = [&file[..2], &[MARKER, MARKER], &file[2..]].concat();
        assert_eq!(decode(&filled, WIDTH), decode(file, WIDTH), "bytes that fill up to a marker");
    }

    #[test]
    fn scan_without_new_bits_is_passed_over() {
        for (name, file, _) in PICTURES {
            let scan = file.windows(2).position(|pair| pair == [MARKER, START_OF_SCAN]).expect("a scan");
            let header = &file[scan..scan + 2 + usize::from(be16(file, scan + 2).expect("its header's length"))];
            let (whole, end) = file.split_at(file.len() - 2);
            let again = [whole, header, &[0x55; COEFFICIENTS], end].concat();
            assert_eq!(decode(&again, WIDTH), decode(file, WIDTH), "{name}");
        }
    }

    #[test]
    fn scan_names_each_component_once() {
        let (_, file, _) = PICTURES[0];
        let place = |marker: u8| file.windows(2).position(|pair| pair == [MARKER, marker]).expect("a marker");
        let in_frame = [10, 13, 16].map(|at| place(BASELINE) + at);
        let in_scan = [5, 7, 9].map(|at| place(START_OF_SCAN) + at);
        let mut one = file.to_vec();
        in_scan.into_iter().for_each(|at| one[at] = file[in_frame[0]]);
        assert_eq!(decode(&one, WIDTH), Err(Flaw), "one component three times");
        in_frame.into_iter().for_each(|at| one[at] = file[in_frame[0]]);
        assert_eq!(decode(&one, WIDTH), decode(file, WIDTH), "three that bear one id");
    }

    #[test]
    fn damaged_files_end() {
        for (name, file, _) in PICTURES {
            let cut = decode(&file[..file.len() * 3 / 4], WIDTH);
            assert!(cut.is_ok_and(|(width, height, _)| (width, height) == (WIDTH, HEIGHT)), "{name} cut short");
            let mut bent = file.to_vec();
            for at in (2..file.len()).step_by(3) {
                bent[at] ^= 1 << (at % 8);
                let _ = decode(&bent, WIDTH);
                bent[at] ^= 1 << (at % 8);
            }
        }
    }
}
