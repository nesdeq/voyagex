use crate::format::markdown::Style;
use crate::gfx::face::Face;
use crate::ui::elements::Canvas;

/// A face at a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Type {
    pub face: Face,
    pub em: u16,
}

/// How what stands around the text is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    /// A hairline under the title and one over the foot.
    Bare,
    /// A masthead over a date line, and a thick line under both.
    Ruled,
    /// Bands of white on black.
    Inverse,
    /// A menu bar over a desktop, and a window with a title bar.
    Windows,
    /// A large name at the left over a bar that runs off the page.
    Poster,
    /// A double frame with stepped corners around the page, and double lines with a diamond in their middle.
    Gilded,
    /// A band of dots with boxes on it, and a panel around each entry.
    Panels,
}

/// A theme's style values: what every element is set and drawn with.
pub struct Look {
    pub ink: u8,
    pub ground: u8,
    pub regular: Type,
    pub emphasis: Type,
    pub strong: Type,
    /// What stands over or under the line.
    pub script: Type,
    /// What is kept in the lines it was written in, where the widest of them has up to 80, 64 and 48 columns.
    pub fixed: [Type; 3],
    /// For a face with one cut alone, the pixels by which strong text is set a second time and emphasis is underlined; 0 where the cuts are real.
    pub smear: i32,
    /// From one baseline of the text to the next.
    pub leading: i32,
    pub is_justified: bool,
    /// How far a paragraph's first line stands in, and the space between paragraphs.
    pub indent: i32,
    pub gap: i32,
    pub margin: i32,
    /// The least space between two entries of a list: as much as lets a page hold five of them at the medium size, and no sixth.
    pub apart: i32,
    /// The face of an article's first letter where it stands two lines high.
    pub capital: Option<Type>,
    pub headline: Type,
    pub title: Type,
    pub label: Type,
    pub masthead: Type,
    pub chrome: Chrome,
    /// Paints the picture the Kindle sleeps with.
    pub art: fn(&mut Canvas),
}

impl Look {
    pub fn of(&self, style: Style) -> Type {
        match style {
            Style::Regular => self.regular,
            Style::Emphasis => self.emphasis,
            Style::Strong => self.strong,
            Style::Raised | Style::Lowered => self.script,
        }
    }

    /// What is typed is set as a title is, but where that does not tell small letters from capitals as strong text.
    pub fn typed(&self) -> Type {
        if self.title.face.has_small_letters() { self.title } else { self.strong }
    }

    /// Every face and size the look sets something in, with the signs of formulas at the sizes an article's text is set in.
    pub fn types(&self) -> impl Iterator<Item = Type> {
        let around = [self.headline, self.title, self.label, self.masthead];
        let text = [self.regular, self.emphasis, self.strong, self.script].into_iter().chain(self.fixed);
        let signs = text.clone().map(|kind| Type { face: Face::Math, ..kind });
        text.chain(signs).chain(around).chain(self.capital)
    }
}
