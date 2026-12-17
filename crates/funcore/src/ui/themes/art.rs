use alloc::format;
use alloc::string::String;

use crate::domain::power::EDITION;
use crate::gfx::{Rect, drawing};
use crate::ui::elements::{Canvas, PAD};

const NAME: &str = "Voyagex";
const LINE: &str = "New articles come at half past six.";
const _: () = assert!(EDITION.0 == 6 && EDITION.1 == 30, "the line names the edition's time");

fn inset(area: &Rect, by: i32) -> Rect {
    Rect { left: area.left + by, top: area.top + by, width: area.width - 2 * by, height: area.height - 2 * by }
}

/// Paints shapes of SVG over the whole page, whose pixels they count.
fn draw(canvas: &mut Canvas, shapes: &str) {
    let area = canvas.area();
    let file = format!("<svg viewBox=\"0 0 {} {}\">{shapes}</svg>", area.width, area.height);
    if let Some(drawn) = drawing::paint(&file, area.width as usize, &|_, _, _| None) {
        canvas.picture.draw(0, 0, &drawn);
    }
}

/// A path around a circle: four curves, whose handles are this part of the radius long.
fn circle(x: i32, y: i32, radius: i32, fill: &str) -> String {
    const HANDLE: f32 = 0.5523;
    let (x, y, r) = (x as f32, y as f32, radius as f32);
    let (h, left, right, top, bottom) = (r * HANDLE, x - r, x + r, y - r, y + r);
    format!(
        "<path fill=\"{fill}\" d=\"M{x} {top}C{} {top} {right} {} {right} {y}C{right} {} {} {bottom} {x} {bottom}C{} {bottom} {left} {} {left} {y}C{left} {} {} {top} {x} {top}Z\"/>",
        x + h,
        y - h,
        y + h,
        x + h,
        x - h,
        y + h,
        y - h,
        x - h
    )
}

/// A title page: the name in a double frame over a diamond of squares.
pub fn book(canvas: &mut Canvas) {
    let (look, area) = (canvas.look, canvas.area());
    canvas.fill(&area, look.ground);
    for (by, line) in [(56, 8), (76, 2)] {
        canvas.picture.frame(&inset(&area, by), line, look.ink);
    }
    let middle = area.height * 2 / 5;
    canvas.centred(look.headline, &area, middle, NAME);
    let (side, centre) = (12, area.width / 2);
    for row in -3i32..=3 {
        let reach = 3 - row.abs();
        for column in -reach..=reach {
            let square = Rect {
                left: centre + column * 2 * side - side / 2,
                top: middle + 120 + row * 2 * side,
                width: side,
                height: side,
            };
            canvas.fill(&square, look.ink);
        }
    }
    canvas.centred(look.label, &area, area.height * 3 / 4, LINE);
}

/// A front page gone quiet: the masthead over columns of gray lines.
pub fn newspaper(canvas: &mut Canvas) {
    const GRAYS: [u8; 3] = [0x99, 0xBB, 0xDD];
    let (look, area) = (canvas.look, canvas.area());
    canvas.fill(&area, look.ground);
    let column = inset(&area, look.margin);
    let top = column.top + canvas.line(look.masthead);
    canvas.centred(look.masthead, &area, column.top + canvas.ascent(look.masthead), NAME);
    canvas.fill(&Rect { top, height: 8, ..column }, look.ink);
    canvas.fill(&Rect { top: top + 14, height: 2, ..column }, look.ink);
    canvas.centred(look.label, &area, top + 22 + canvas.line(look.label), LINE);
    let (columns, gutter) = (3, 32);
    let width = (column.width - (columns - 1) * gutter) / columns;
    for (index, gray) in (0..columns).zip(GRAYS) {
        let left = column.left + index * (width + gutter);
        for y in (top + 140..column.bottom()).step_by(28) {
            canvas.fill(&Rect { left, top: y, width, height: 12 }, gray);
        }
    }
}

/// A dark screen with a prompt and its cursor.
pub fn terminal(canvas: &mut Canvas) {
    let (look, area) = (canvas.look, canvas.area());
    canvas.fill(&area, look.ink);
    let (kind, left) = (look.headline, look.margin);
    let line = canvas.line(kind);
    let baseline = area.height / 2;
    canvas.text_in(kind, left, baseline - 2 * line, "voyagex", look.ground);
    canvas.text_in(look.label, left, baseline - line, LINE, look.ground);
    let end = canvas.text_in(kind, left, baseline + line, "> sleep ", look.ground);
    let cursor = Rect {
        left: end,
        top: baseline + line - canvas.ascent(kind) * 3 / 4,
        width: i32::from(kind.em) / 2,
        height: canvas.ascent(kind) * 3 / 4,
    };
    canvas.fill(&cursor, look.ground);
}

/// A desktop with one window that says good night.
pub fn mac(canvas: &mut Canvas) {
    let (look, area, square) = (canvas.look, canvas.area(), canvas.look.smear);
    canvas.fill(&area, look.ground);
    let window =
        Rect { left: area.width / 6, top: area.height / 3, width: area.width * 2 / 3, height: area.height / 4 };
    canvas.desktop(&window);
    canvas.picture.frame(&inset(&window, 2 * square), square, look.ink);
    canvas.centred(look.headline, &window, window.top + window.height / 2, "Good night.");
    canvas.centred(look.label, &window, window.top + window.height * 3 / 4, LINE);
}

/// A poster: a black disc that sets behind ever thicker bars, and the name under it over a bar that runs off the page.
pub fn swiss(canvas: &mut Canvas) {
    let (look, area) = (canvas.look, canvas.area());
    let radius = area.width * 2 / 5;
    let (x, y) = (area.width - radius - look.margin, area.height * 2 / 5);
    draw(canvas, &circle(x, y, radius, "black"));
    for (number, top) in (1..).zip((y..y + radius).step_by(4 * PAD as usize)) {
        canvas.fill(&Rect { top, height: number * PAD / 2, ..area }, look.ground);
    }
    let baseline = area.height * 4 / 5;
    canvas.text(look.masthead, look.margin, baseline, NAME);
    canvas.fill(&Rect { left: look.margin, top: baseline + 2 * PAD, width: area.width, height: PAD }, look.ink);
    canvas.text(look.label, look.margin, baseline + 4 * PAD + canvas.line(look.label), LINE);
}

/// A sun with its rays over the sea, in a stepped frame.
pub fn deco(canvas: &mut Canvas) {
    const RAYS: i32 = 12;
    let (look, area) = (canvas.look, canvas.area());
    let (x, y) = (area.width / 2, area.height * 2 / 3);
    let radius = area.width / 2 - look.margin;
    // The rays and the gaps between them are alike wide: 180 degrees over twice their number.
    let ray = |number: i32| {
        let turn = (2 * number + 1 - RAYS) * 90 / RAYS;
        let half = |radius: i32| radius as f32 * 45f32.to_radians() / RAYS as f32;
        let (near, far) = (radius / 3, radius);
        let wedge = format!(
            "M{} {}h{}L{} {}h{}Z",
            x as f32 - half(near),
            y - near,
            2.0 * half(near),
            x as f32 + half(far),
            y - far,
            -2.0 * half(far)
        );
        format!("<path transform=\"rotate({turn} {x} {y})\" d=\"{wedge}\"/>")
    };
    draw(canvas, &((0..RAYS).map(ray).collect::<String>() + &circle(x, y, radius / 4, "black")));
    canvas.fill(&Rect { top: y, height: area.height - y, ..area }, look.ground);
    for step in 0..6 {
        let width = 2 * radius - step * radius / 4;
        canvas.fill(&Rect { left: x - width / 2, top: y + PAD + step * 2 * PAD, width, height: PAD / 2 }, look.ink);
    }
    canvas.rim();
    let baseline = area.height / 6;
    canvas.centred(look.masthead, &area, baseline, NAME);
    canvas.part(&Rect { left: x - radius / 2, width: radius, ..area }, baseline + 3 * PAD);
    canvas.centred(look.label, &area, area.height * 9 / 10, LINE);
}

/// A burst that snores between two bands of dots.
pub fn comic(canvas: &mut Canvas) {
    const SPIKES: i32 = 20;
    let (look, area) = (canvas.look, canvas.area());
    let (x, y) = (area.width / 2, area.height / 2);
    let radius = area.width / 2 - look.margin;
    let burst = |by: i32, fill: &str| {
        let spike = |number: i32| {
            let turn = number * 360 / SPIKES;
            let high = y + by - if number % 2 == 0 { radius } else { radius * 4 / 5 };
            let (half, low) = (radius / 5 - by / 2, y - radius / 2);
            format!(
                "<path transform=\"rotate({turn} {x} {y})\" fill=\"{fill}\" d=\"M{} {low}L{x} {high}L{} {low}Z\"/>",
                x - half,
                x + half
            )
        };
        (0..SPIKES).map(spike).collect::<String>() + &circle(x, y, radius * 3 / 5 - by / 2, fill)
    };
    draw(canvas, &(burst(0, "black") + &burst(2 * PAD, "white")));
    let band = y - radius - PAD;
    canvas.dots(&Rect { height: band, ..area });
    canvas.dots(&Rect { top: area.height - band, height: band, ..area });
    for (line, word) in (-1..).zip(["Zzz", "Zzzz", "Zzzzz"]) {
        let baseline = y + line * canvas.line(look.masthead) + canvas.ascent(look.masthead) / 3;
        canvas.centred(look.masthead, &Rect { left: line * 2 * PAD, ..area }, baseline, word);
    }
    let width = canvas.width(look.label, LINE) + 4 * PAD;
    let sheet = Rect { left: x - width / 2, top: area.height - band / 2 - 3 * PAD, width, height: 6 * PAD };
    canvas.panel(&sheet);
    canvas.centred(look.label, &area, canvas.middle(look.label, &sheet, 0), LINE);
}
