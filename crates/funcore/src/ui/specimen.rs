use alloc::format;

use crate::gfx::face::{DEFAULT_POINTS, Face, Fonts, pixels};
use crate::gfx::font::PIXEL;
use crate::gfx::picture::Picture;
use crate::gfx::{BLACK, Refresh, WHITE, Waveform};

const MARGIN: i32 = 40;

/// Paints a line in every face at its size nearest the default, then the first face at each of its sizes with a character no strike holds, and returns how the panel is to show it.
pub fn paint(picture: &mut Picture, fonts: &Fonts) -> Refresh {
    let area = picture.area();
    picture.fill(&area, WHITE);
    let default = pixels(DEFAULT_POINTS);
    let nearest = |face: Face| face.sizes().into_iter().min_by_key(|em| em.abs_diff(default));
    let faces = Face::ALL.into_iter().filter_map(|face| Some((face, nearest(face)?, "Fjord quiz? To AVA.")));
    let first = Face::ALL[0];
    let sizes = first.sizes().into_iter().map(|em| (first, em, "\u{201C}Zo\u{EB}\u{2019}s caf\u{E9}\u{201D}: \u{3A9}"));
    let mut baseline = MARGIN;
    for (face, em, sample) in faces.chain(sizes) {
        let Some(strike) = fonts.strike(face, em) else { continue };
        baseline += strike.line_height();
        strike.draw(picture, MARGIN * PIXEL, baseline, &format!("{} {em}: {sample}", face.name()), BLACK);
    }
    Refresh { area, waveform: Waveform::Gc16, is_full: true }
}
