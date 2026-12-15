use crate::ui::elements::Canvas;

/// Paints the lines alone on the page, centred.
pub fn paint(canvas: &mut Canvas, lines: &[&str]) {
    let (look, area) = (canvas.look, canvas.area());
    canvas.fill(&area, look.ground);
    let step = canvas.line(look.title);
    let mut baseline = (area.height - step * lines.len() as i32) / 2;
    for line in lines {
        baseline += step;
        canvas.centred(look.title, &area, baseline, line);
    }
}
