use crate::domain::power;
use crate::gfx::Rect;
use crate::ui::elements::{Canvas, TARGET};

const PAD: i32 = 16;
const LINE: i32 = 2;
const EDGE: i32 = 6;

/// Where the quick panel lies, and the band of it that sets the light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub area: Rect,
    pub slider: Rect,
}

/// Paints the quick panel over the top of what is shown: the light's slider, and lines under it.
pub fn paint(canvas: &mut Canvas, light: u16, lines: &[&str]) -> Panel {
    let (look, whole) = (canvas.look, canvas.area());
    let step = canvas.line(look.title) + PAD;
    let slider = Rect { left: look.margin, top: PAD, width: whole.width - 2 * look.margin, height: TARGET };
    let height = slider.bottom() + lines.len() as i32 * step + 2 * PAD;
    let area = Rect { height, ..whole };
    canvas.fill(&area, look.ground);
    canvas.fill(&Rect { top: area.bottom() - EDGE, height: EDGE, ..area }, look.ink);
    let mut baseline = slider.bottom() + canvas.ascent(look.title);
    for line in lines {
        let shown = canvas.fitted(look.title, line, slider.width);
        canvas.text(look.title, slider.left, baseline, &shown);
        baseline += step;
    }
    paint_slider(canvas, &slider, light);
    Panel { area, slider }
}

/// Paints the slider: its name over a bar that is filled as far as the level's place on it.
pub fn paint_slider(canvas: &mut Canvas, slider: &Rect, light: u16) {
    let look = canvas.look;
    canvas.fill(slider, look.ground);
    let name = canvas.label("Light");
    canvas.text(look.label, slider.left, slider.top + canvas.ascent(look.label), &name);
    let bar = Rect { top: slider.top + slider.height / 2, height: slider.height / 3, ..*slider };
    canvas.picture.frame(&bar, LINE, look.ink);
    canvas.fill(&Rect { width: power::place_of(light, bar.width), ..bar }, look.ink);
}
