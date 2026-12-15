use crate::gfx::{Geometry, Refresh, Waveform};

/// The grays the panel tells apart, each one bar of the card.
const LEVELS: usize = 16;

/// Paints a bar of every gray, dark to light across the upper half and light to dark across the lower.
pub fn paint(geometry: &Geometry, pixels: &mut [u8]) -> Refresh {
    let width = geometry.width as usize;
    let upper_rows = geometry.height as usize / 2;
    for (y, row) in pixels.chunks_mut(geometry.stride as usize).enumerate() {
        for (x, pixel) in row[..width].iter_mut().enumerate() {
            let bar = x * LEVELS / width;
            let level = if y < upper_rows { bar } else { LEVELS - 1 - bar };
            *pixel = (level * usize::from(u8::MAX) / (LEVELS - 1)) as u8;
        }
    }
    Refresh { waveform: Waveform::Gc16, is_full: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_of_every_gray() {
        let geometry = Geometry { width: 32, height: 4, stride: 40, left: 0, top: 0, bits: 8, gray: 1 };
        let mut pixels = vec![0x55; geometry.visible(160).expect("the card's format").len()];
        let refresh = paint(&geometry, &mut pixels);
        let upper: Vec<u8> = pixels[..32].iter().copied().step_by(2).collect();
        let lower: Vec<u8> = pixels[3 * 40..].iter().copied().step_by(2).collect();
        let grays: Vec<u8> = (0..16).map(|level| level * 0x11).collect();
        assert_eq!(upper, grays, "the upper half runs from black to white in 16 even steps");
        assert_eq!(lower, grays.iter().rev().copied().collect::<Vec<_>>(), "the lower half runs back");
        assert_eq!(pixels[32..40], [0x55; 8], "the bytes between a row's end and its stride are left alone");
        assert_eq!(refresh, Refresh { waveform: Waveform::Gc16, is_full: true }, "16 grays need the full waveform");
    }
}
