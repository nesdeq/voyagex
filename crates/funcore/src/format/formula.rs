use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::base::text;
use crate::format::TEXT_MOST;
use crate::format::html::{self, Token};
use crate::format::markdown::Style;

/// The signs that stand between two things with a space on either side.
const INFIX: &str = "=<>≤≥≠≈≡∼≃≅∝≪≫≺≻∈∉∋⊂⊃⊆⊇→←↔⇒⇐⇔↦⟶⟵⟹⟺↪+−-±∓×⋅·∘∙∗⋆⊕⊗⊙∧∨∪∩∖≔:∣⊥⟂⊢⊨";
/// The signs that are followed by a space, those that open and those that close a bracket.
const PAUSES: &str = ",;";
const OPENING: &str = "([{⟨⌈⌊";
const CLOSING: &str = ")]}⟩⌉⌋!";
/// The signs that act on all that follows them, with what stands over and under them.
const LARGE: &str = "∑∏∐∫∮⋃⋂⨁⨂⨆⋁⋀";
/// The sign between the name of a function and what it is of, which is not seen.
const APPLIED: &str = "\u{2061}";
/// The other signs that are not seen: what is multiplied, listed or added without one.
const UNSEEN: [char; 4] = ['\u{2062}', '\u{2063}', '\u{2064}', '\u{200B}'];
/// The braces drawn over or under a part of a formula.
const BRACES: &str = "⏞⏟⏜⏝⎴⎵";
/// The accents as they are written by themselves, and as the characters that set them over the letter before.
const ACCENTS: [(&str, char); 14] = [
    ("^", '\u{302}'),
    ("ˆ", '\u{302}'),
    ("~", '\u{303}'),
    ("˜", '\u{303}'),
    ("¯", '\u{304}'),
    ("‾", '\u{305}'),
    ("―", '\u{305}'),
    ("˘", '\u{306}'),
    ("˙", '\u{307}'),
    ("¨", '\u{308}'),
    ("ˇ", '\u{30C}'),
    ("´", '\u{301}'),
    ("`", '\u{300}'),
    ("→", '\u{20D7}'),
];
/// The accents that stand over every letter of what they are set on.
const BARS: [char; 2] = ['\u{304}', '\u{305}'];

/// A part of a formula.
enum Node {
    /// A name, a number or words, and whether it is slanted as the name of a quantity is.
    Name(String, bool),
    Sign(String),
    Space,
    Row(Vec<Node>),
    /// What it is of, what stands lowered beside it, and what stands raised.
    Script(Box<Node>, Option<Box<Node>>, Option<Box<Node>>),
    Fraction(Box<Node>, Box<Node>),
    /// What the root is of, and which one it is where it is not the square root.
    Root(Box<Node>, Option<Box<Node>>),
    Accented(Box<Node>, char),
    /// The rows of a matrix or of cases.
    Table(Vec<Node>),
}

/// The text of a formula on one line, each stretch with its style, from the tokens within its `math` element; nothing where they hold more than a text may.
pub fn runs(tokens: &[Token]) -> Vec<(String, Style)> {
    let length = |token: &Token| if let Token::Text(text) | Token::Raw(text) = token { text.len() } else { 0 };
    let mut line = Line::default();
    if tokens.iter().map(length).sum::<usize>() <= TEXT_MOST {
        line.node(&Node::Row(children(tokens, &mut 0, 0)), None);
    }
    line.runs
}

/// The parts up to the closing tag of the element that is open and lies so deep, or to the tokens' end.
fn children(tokens: &[Token], at: &mut usize, depth: usize) -> Vec<Node> {
    let mut nodes = Vec::new();
    while let Some(token) = tokens.get(*at) {
        *at += 1;
        match token {
            Token::Open { name, attributes } => nodes.extend(node(name, attributes, tokens, at, depth + 1)),
            Token::Close(_) => break,
            _ => {}
        }
    }
    nodes
}

/// The text up to the closing tag of the element that is open.
fn words(tokens: &[Token], at: &mut usize) -> String {
    let (mut text, mut depth) = (String::new(), 1);
    while depth > 0
        && let Some(token) = tokens.get(*at)
    {
        *at += 1;
        match token {
            Token::Open { .. } => depth += 1,
            Token::Close(_) => depth -= 1,
            Token::Text(written) => text += &html::decode(written),
            Token::Raw(written) => text += written,
            Token::Code(_) => {}
        }
    }
    text::line(&text).replace(UNSEEN, "")
}

/// The part that an element is whose opening tag has been read; none for what is not seen, or lies too deep.
fn node(name: &str, attributes: &str, tokens: &[Token], at: &mut usize, depth: usize) -> Option<Node> {
    let is_upright = || html::attribute(attributes, "mathvariant").as_deref() == Some("normal");
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "mi" => {
            let text = words(tokens, at);
            let is_slanted = text.chars().count() == 1 && text.starts_with(char::is_alphabetic) && !is_upright();
            return Some(Node::Name(text, is_slanted));
        }
        "mn" | "mtext" | "ms" => return Some(Node::Name(words(tokens, at), false)),
        "mo" => return Some(Node::Sign(words(tokens, at))),
        _ if depth > html::DEEPEST => {
            words(tokens, at);
            return None;
        }
        _ => {}
    }
    let mut parts = children(tokens, at, depth).into_iter();
    let mut next = || Box::new(parts.next().unwrap_or(Node::Row(Vec::new())));
    let whole = match name.as_str() {
        "annotation" | "annotation-xml" | "mphantom" => return None,
        "mspace" => Node::Space,
        "msub" => Node::Script(next(), Some(next()), None),
        "msup" => Node::Script(next(), None, Some(next())),
        "msubsup" | "munderover" => Node::Script(next(), Some(next()), Some(next())),
        "munder" | "mover" => {
            let (base, mark) = (next(), next());
            let sign = if let Node::Sign(sign) = &*mark { sign.as_str() } else { "" };
            let accent = ACCENTS.iter().find(|(written, _)| *written == sign && name == "mover");
            match accent {
                Some((_, accent)) => Node::Accented(base, *accent),
                None if BRACES.contains(sign) && !sign.is_empty() => *base,
                None if name == "munder" => Node::Script(base, Some(mark), None),
                None => Node::Script(base, None, Some(mark)),
            }
        }
        "mfrac" => Node::Fraction(next(), next()),
        "mroot" => Node::Root(next(), Some(next())),
        "msqrt" => Node::Root(Box::new(Node::Row(parts.collect())), None),
        "mtable" => Node::Table(parts.collect()),
        _ => Node::Row(parts.collect()),
    };
    Some(whole)
}

/// The sign a part begins with, where it begins with one.
fn first_sign(node: &Node) -> Option<&str> {
    match node {
        Node::Sign(sign) => Some(sign),
        Node::Row(nodes) => nodes.first().and_then(first_sign),
        Node::Script(base, ..) => first_sign(base),
        _ => None,
    }
}

/// Whether a part ends, or begins, with the name of a function, as `log` is, which stands apart from what is beside it.
fn meets_function(node: &Node, is_at_end: bool) -> bool {
    match node {
        Node::Name(name, _) => name.chars().count() > 1 && name.chars().all(char::is_alphabetic),
        Node::Row(nodes) => {
            let part = if is_at_end { nodes.last() } else { nodes.first() };
            part.is_some_and(|part| meets_function(part, is_at_end))
        }
        Node::Script(base, ..) => meets_function(base, is_at_end),
        _ => false,
    }
}

fn is_among(sign: &str, signs: &str) -> bool {
    !sign.is_empty() && signs.contains(sign)
}

/// Whether what follows acts on a part, as on a sum or on a limit, and so stands apart from its scripts.
fn is_large(node: &Node) -> bool {
    match node {
        Node::Sign(sign) => is_among(sign, LARGE),
        Node::Name(name, _) => name.chars().count() > 1,
        _ => false,
    }
}

/// A formula on its way onto a line.
#[derive(Default)]
struct Line {
    runs: Vec<(String, Style)>,
    /// Whether it stands under a bar, and so has none of its own.
    is_barred: bool,
}

impl Line {
    /// A line for a part of this one.
    fn within(&self) -> Self {
        Self { is_barred: self.is_barred, ..Self::default() }
    }

    fn push(&mut self, text: &str, style: Style) {
        match self.runs.last_mut().filter(|(_, last)| *last == style) {
            Some((run, _)) => run.push_str(text),
            None if !text.is_empty() => self.runs.push((text.into(), style)),
            None => {}
        }
    }

    /// Sets a part on the line, or within a script, whose style all of it then has.
    fn node(&mut self, node: &Node, script: Option<Style>) {
        let style = script.unwrap_or(Style::Regular);
        match node {
            Node::Name(name, is_slanted) => {
                self.push(name, script.unwrap_or(if *is_slanted { Style::Emphasis } else { Style::Regular }));
            }
            Node::Sign(sign) => self.push(sign, style),
            Node::Space => self.push(" ", style),
            Node::Row(nodes) => self.row(nodes, script),
            Node::Script(base, under, over) => {
                self.node(base, script);
                for (part, moved, mark) in [(under, Style::Lowered, "_"), (over, Style::Raised, "^")] {
                    let Some(part) = part else { continue };
                    match script {
                        // A script of a script keeps its line and is told by a mark.
                        Some(style) => {
                            self.push(mark, style);
                            self.grouped(part, script);
                        }
                        None => self.node(part, Some(moved)),
                    }
                }
                if script.is_none() && is_large(base) {
                    self.push(" ", Style::Regular);
                }
            }
            Node::Fraction(over, under) => {
                self.grouped(over, script);
                self.push("/", style);
                self.grouped(under, script);
            }
            Node::Root(of, which) => {
                if let Some(which) = which {
                    self.node(which, Some(script.unwrap_or(Style::Raised)));
                }
                self.push("√", style);
                self.grouped(of, script);
            }
            Node::Accented(base, accent) if BARS.contains(accent) => {
                if self.is_barred {
                    return self.node(base, script);
                }
                let mut line = Self { is_barred: true, ..Self::default() };
                line.node(base, script);
                for (text, style) in &line.runs {
                    self.push(&text.chars().flat_map(|letter| [letter, *accent]).collect::<String>(), *style);
                }
            }
            Node::Accented(base, accent) => {
                let mut line = self.within();
                line.node(base, script);
                if let Some((text, _)) = line.runs.last_mut() {
                    text.push(*accent);
                }
                line.runs.iter().for_each(|(text, style)| self.push(text, *style));
            }
            Node::Table(rows) => {
                for (place, row) in rows.iter().enumerate() {
                    self.push(if place > 0 { "; " } else { "" }, style);
                    let Node::Row(cells) = row else { continue };
                    for (place, cell) in cells.iter().enumerate() {
                        self.push(if place > 0 { " " } else { "" }, style);
                        self.node(cell, script);
                    }
                }
            }
        }
    }

    /// Sets the parts of a row, with spaces around the signs that stand between two of them.
    fn row(&mut self, nodes: &[Node], script: Option<Style>) {
        let style = script.unwrap_or(Style::Regular);
        let mut before: Option<&Node> = None;
        // Whether that ends with the name of a function, once it was asked: any number of signs may follow it.
        let mut is_function = None;
        for (place, node) in nodes.iter().enumerate() {
            let sign = if let Node::Sign(sign) = node { sign.as_str() } else { "" };
            // A sign after another one, or after none, belongs to what follows it.
            let follows = match before {
                None => false,
                Some(Node::Sign(sign)) => is_among(sign, CLOSING),
                Some(_) => true,
            };
            let has_next = place + 1 < nodes.len();
            if sign == APPLIED {
                let opens = nodes.get(place + 1).and_then(first_sign).is_some_and(|sign| is_among(sign, OPENING));
                self.push(if opens { "" } else { " " }, style);
            } else if sign.is_empty() && matches!(node, Node::Sign(_)) {
                // A product that is written without a sign.
                let after = nodes.get(place + 1).is_some_and(|next| meets_function(next, false));
                let ends = || before.is_some_and(|before| meets_function(before, true));
                let is_apart = after || *is_function.get_or_insert_with(ends);
                self.push(if is_apart { " " } else { "" }, style);
                continue;
            } else if is_among(sign, INFIX) && follows && has_next && script.is_none() {
                self.push(&[" ", sign, " "].concat(), style);
            } else if is_among(sign, PAUSES) && has_next {
                self.push(&[sign, if script.is_none() { " " } else { "" }].concat(), style);
            } else {
                self.node(node, script);
            }
            if sign != APPLIED {
                (before, is_function) = (Some(node), None);
            }
        }
    }

    /// Sets a part between brackets where it is more than one thing.
    fn grouped(&mut self, node: &Node, script: Option<Style>) {
        let mut line = self.within();
        line.node(node, script);
        let text: String = line.runs.iter().map(|(text, _)| text.as_str()).collect();
        let is_one = !matches!(node, Node::Fraction(..)) && is_single(node, text.trim());
        let style = script.unwrap_or(Style::Regular);
        self.push(if is_one { "" } else { "(" }, style);
        line.runs.iter().for_each(|(text, style)| self.push(text, *style));
        self.push(if is_one { "" } else { ")" }, style);
    }
}

/// Whether a part needs no brackets: one name, number or script, or a row of one such part.
fn is_single(node: &Node, text: &str) -> bool {
    match node {
        Node::Row(nodes) if nodes.len() == 1 => is_single(&nodes[0], text),
        Node::Row(_) => text.is_empty() || text.chars().all(|character| character.is_ascii_digit()),
        _ => true,
    }
}

/// The text of a formula without its styles, for where none can be shown.
pub fn plain(runs: &[(String, Style)]) -> String {
    let mut text = String::new();
    for (run, style) in runs {
        match style {
            Style::Raised => text += &["^", run].concat(),
            Style::Lowered => text += &["_", run].concat(),
            _ => text += run,
        }
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula as Markdown would mark it.
    fn line(math: &str) -> String {
        let mark = |(text, style): &(String, Style)| match style {
            Style::Emphasis => ["*", text, "*"].concat(),
            Style::Raised => ["<sup>", text, "</sup>"].concat(),
            Style::Lowered => ["<sub>", text, "</sub>"].concat(),
            _ => text.clone(),
        };
        runs(&html::tokens(math)).iter().map(mark).collect()
    }

    #[test]
    fn scripts_stand_over_and_under_the_line() {
        let math = "<semantics><mrow><msubsup><mi>x</mi><mi>i</mi><mn>2</mn></msubsup><mo>=</mo><mrow><mo>−</mo><mn>1</mn></mrow></mrow><annotation encoding=\"application/x-tex\">x_i^2=-1</annotation></semantics>";
        assert_eq!(
            line(math),
            "*x*<sub>i</sub><sup>2</sup> = −1",
            "a sign between two has spaces, one before one has none"
        );
        let nested =
            "<msup><mi>e</mi><mrow><mo>-</mo><msub><mi>a</mi><mrow><mi>i</mi><mi>j</mi></mrow></msub></mrow></msup>";
        assert_eq!(line(nested), "*e*<sup>-a_(ij)</sup>", "a script of a script is told by its mark");
        let sum = "<munderover><mo>∑</mo><mrow><mi>k</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><mi>k</mi>";
        assert_eq!(line(sum), "∑<sub>k=1</sub><sup>n</sup> *k*");
    }

    #[test]
    fn fractions_and_roots_have_the_brackets_they_need() {
        let frac = |over: &str, under: &str| line(&["<mfrac>", over, under, "</mfrac>"].concat());
        let sum = "<mrow><mi>a</mi><mo>+</mo><mn>1</mn></mrow>";
        assert_eq!(frac("<mn>1</mn>", "<mi>N</mi>"), "1/*N*");
        assert_eq!(frac(sum, "<mrow><mn>2</mn><mi>b</mi></mrow>"), "(*a* + 1)/(2*b*)");
        assert_eq!(line(&["<msqrt>", sum, "</msqrt>"].concat()), "√(*a* + 1)");
        assert_eq!(line("<mroot><mi>x</mi><mn>3</mn></mroot>"), "<sup>3</sup>√*x*");
    }

    #[test]
    fn functions_accents_and_words() {
        let log = "<mrow><msub><mi>log</mi><mn>2</mn></msub><mo>\u{2061}</mo><mi>N</mi></mrow>";
        assert_eq!(line(log), "log<sub>2</sub>  *N*");
        let min =
            "<mrow><mi>min</mi><mo>\u{2061}</mo><mrow><mo>(</mo><mi>a</mi><mo>,</mo><mi>b</mi><mo>)</mo></mrow></mrow>";
        assert_eq!(line(min), "min(*a*, *b*)");
        let product = "<mi>N</mi><mo>\u{200B}</mo><mrow><mi>log</mi><mo>\u{2061}</mo><mi>log</mi></mrow><mo>\u{200B}</mo><mi>N</mi>";
        assert_eq!(line(product), "*N* log log *N*", "a function stands apart from what it is multiplied with");
        let signs = "<mo>\u{2062}</mo><mo>\u{2062}</mo>";
        assert_eq!(line(&["<mi>log</mi>", signs, "<mi>N</mi>", signs, "<mi>N</mi>"].concat()), "log  *NN*");
        assert_eq!(line("<mn>2</mn><mo>\u{2062}</mo><mi>N</mi>"), "2*N*");
        let spaced = "<math><mrow><mi>a</mi><mspace width=\"1em\"/><mi>b</mi></mrow><mo>=</mo><mn>1</mn></math>";
        assert_eq!(line(spaced), "*a* *b* = 1", "a space holds nothing of what follows it");
        assert_eq!(line("<mover accent=\"true\"><mi>N</mi><mo>^</mo></mover>"), "*N\u{302}*");
        assert_eq!(line("<mover><mrow><mi>A</mi><mi>B</mi></mrow><mo>¯</mo></mover>"), "*A\u{304}B\u{304}*");
        let over = |math: &str, signs: &[&str]| {
            let accents: String = signs.iter().map(|sign| format!("<mo>{sign}</mo></mover>")).collect();
            line(&["<mover>".repeat(signs.len()), math.into(), accents].concat())
        };
        assert_eq!(
            over("<mi>x</mi>", &["¯", "^", "‾"]),
            "*x\u{305}\u{302}\u{305}*",
            "of two bars the outer one is set"
        );
        let root = "<msqrt><mover><mi>x</mi><mo>¯</mo></mover></msqrt>";
        assert_eq!(over(root, &["¯"]), "√\u{304}*x\u{304}*", "also over what stands under a root");
        assert_eq!(line("<munder><mi>x</mi><mo>⏟</mo></munder>"), "*x*", "a brace is left out");
        let cases = "<mo>{</mo><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mtext>if so</mtext></mtd></mtr><mtr><mtd><mn>0</mn></mtd></mtr></mtable>";
        assert_eq!(line(cases), "{1 if so; 0");
        assert_eq!(line("<mphantom><mi>x</mi></mphantom><mo>∼</mo><mn>10</mn>"), "∼10");
    }

    #[test]
    fn formula_without_styles() {
        let runs = runs(&html::tokens("<msup><mi>x</mi><mn>2</mn></msup>"));
        assert_eq!(plain(&runs), "x^2");
    }

    #[test]
    fn what_lies_too_deep_or_is_too_long_is_left_out() {
        let nested = |depth: usize| {
            let (open, close) = ("<mrow>".repeat(depth), "</mrow>".repeat(depth));
            line(&[&open, "<mi>x</mi>", &close, "<mn>1</mn>"].concat())
        };
        assert_eq!((nested(html::DEEPEST), nested(2 * html::DEEPEST)), ("*x*1".into(), "1".into()));
        let name = |length: usize| line(&["<mi>", &"x".repeat(length), "</mi><mn>1</mn>"].concat()).len();
        assert_eq!((name(TEXT_MOST - 1), name(TEXT_MOST)), (TEXT_MOST, 0), "nor is what is longer than a text may be");
    }
}
