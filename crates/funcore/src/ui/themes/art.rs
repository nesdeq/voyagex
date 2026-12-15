use crate::gfx::Rect;
use crate::ui::elements::Canvas;

const NAME: &str = "Voyagex";
const LINE: &str = "The edition comes at half past six.";

fn inset(area: &Rect, by: i32) -> Rect {
    Rect { left: area.left + by, top: area.top + by, width: area.width - 2 * by, height: area.height - 2 * by }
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
    let line = canvas.label(LINE);
    canvas.centred(look.label, &area, area.height * 3 / 4, &line);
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
    let line = canvas.label(LINE);
    canvas.centred(look.label, &area, top + 22 + canvas.line(look.label), &line);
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
    for y in (0..area.height).step_by(square as usize) {
        for x in (((y / square) % 2) * square..area.width).step_by(2 * square as usize) {
            canvas.fill(&Rect { left: x, top: y, width: square, height: square }, look.ink);
        }
    }
    let window =
        Rect { left: area.width / 6, top: area.height / 3, width: area.width * 2 / 3, height: area.height / 4 };
    canvas.fill(&Rect { left: window.left + 2 * square, top: window.top + 2 * square, ..window }, look.ink);
    canvas.fill(&window, look.ground);
    canvas.picture.frame(&window, square, look.ink);
    canvas.picture.frame(&inset(&window, 2 * square), square, look.ink);
    canvas.centred(look.headline, &window, window.top + window.height / 2, "Good night.");
    canvas.centred(look.label, &window, window.top + window.height * 3 / 4, LINE);
}
