use crate::gfx::face::{DEFAULT_POINTS, Face, Fonts, pixels};
use crate::gfx::font::PIXEL;
use crate::gfx::picture::Picture;
use crate::gfx::{BLACK, Refresh, WHITE, Waveform};

/// Paints the lines alone on the page, centred, and returns how the panel is to show it.
pub fn paint(picture: &mut Picture, fonts: &Fonts, lines: &[&str]) -> Refresh {
    let area = picture.area();
    picture.fill(&area, WHITE);
    if let Some(strike) = fonts.strike(Face::ALL[0], pixels(DEFAULT_POINTS)) {
        let mut baseline = (area.height - strike.line_height() * lines.len() as i32) / 2;
        for line in lines {
            baseline += strike.line_height();
            strike.draw(picture, (area.width * PIXEL - strike.width(line)) / 2, baseline, line, BLACK);
        }
    }
    Refresh { area, waveform: Waveform::Gc16, is_full: true }
}
