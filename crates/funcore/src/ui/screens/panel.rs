use alloc::format;
use alloc::string::String;

use crate::domain::power;
use crate::domain::settings::{SIZE_NAMES, SIZES};
use crate::gfx::Rect;
use crate::ui::elements::{Canvas, HAIRLINE, PAD, TARGET};

const EDGE: i32 = 6;

/// Where the menu lies, and in it the button of the row of state, the bands that set the light and the text size, and the buttons that open the articles and the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panel {
    pub area: Rect,
    pub status: Rect,
    pub light: Rect,
    pub size: Rect,
    pub articles: Rect,
    pub settings: Rect,
}

/// Paints the menu over the top of what is shown: what the network does, the light, the text size, the Kindle's state, and the ways to the articles and to the settings.
pub fn paint(canvas: &mut Canvas, status: (&str, [&str; 2]), light: u16, size: usize, state: &[String]) -> Panel {
    let (look, whole) = (canvas.look, canvas.area());
    let column = Rect { left: look.margin, top: PAD, width: whole.width - 2 * look.margin, height: TARGET };
    let state = canvas.facts(state, column.width);
    let line = canvas.line(look.label);
    let (row, [button, _]) = canvas.status(&column, status, true);
    let light_band = Rect { top: row.bottom() + PAD, ..column };
    let sizes = Rect { top: light_band.bottom() + PAD, ..column };
    let told = sizes.bottom() + PAD;
    let width = column.width / 2;
    let articles = Rect { top: told + state.len() as i32 * line + PAD, width, height: TARGET + PAD, ..column };
    let settings = Rect { left: column.right() - width, ..articles };
    let area = Rect { height: settings.bottom() + PAD + EDGE, ..whole };
    // The words of the row make the menu's height, so they are set once to know it and once more on its ground.
    canvas.fill(&area, look.ground);
    canvas.status(&column, status, true);
    canvas.fill(&Rect { top: area.bottom() - EDGE, height: EDGE, ..area }, look.ink);
    for (place, shown) in state.iter().enumerate() {
        canvas.text(look.label, column.left, told + place as i32 * line + canvas.ascent(look.label), shown);
    }
    paint_light(canvas, &light_band, light);
    let name = format!("Text size: {}", SIZE_NAMES[size]);
    paint_bar(canvas, &sizes, &name, SIZES as i32, (size as i32 + 1) * column.width / SIZES as i32);
    canvas.button(&articles, look.title, "Articles");
    canvas.button(&settings, look.title, "Settings");
    Panel { area, status: button, light: light_band, size: sizes, articles, settings }
}

/// Paints the band of the light, filled as far as the level's place on it.
pub fn paint_light(canvas: &mut Canvas, area: &Rect, light: u16) {
    paint_bar(canvas, area, "Light", 1, power::place_of(light, area.width));
}

/// The size whose step of its band lies at this many pixels from its left.
pub fn size_at(place: i32, width: i32) -> usize {
    place.clamp(0, width - 1) as usize * SIZES / width as usize
}

/// Paints a band that sets something: its name over a bar of so many steps that is filled this far.
fn paint_bar(canvas: &mut Canvas, area: &Rect, name: &str, steps: i32, filled: i32) {
    let look = canvas.look;
    canvas.fill(area, look.ground);
    canvas.text(look.label, area.left, area.top + canvas.ascent(look.label), name);
    let bar = Rect { top: area.top + area.height / 2, height: area.height / 3, ..*area };
    canvas.picture.frame(&bar, HAIRLINE, look.ink);
    canvas.fill(&Rect { width: filled, ..bar }, look.ink);
    for step in 1..steps {
        let left = bar.width * step / steps;
        let gray = if left < filled { look.ground } else { look.ink };
        canvas.fill(&Rect { left: bar.left + left, width: HAIRLINE, ..bar }, gray);
    }
}
