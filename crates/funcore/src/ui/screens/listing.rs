use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::domain::library::{Entry, Index, Progress};
use crate::domain::sources::Source;
use crate::ui::screens::menu::Row;

const NO_AUTHOR: &str = "No byline";

/// How many articles a source brought or picked, as a reader is told it.
pub fn count(index: &Index, source: Source) -> String {
    match index.entries.iter().filter(|entry| entry.is_from(source)).count() {
        1 => "1 article".into(),
        count => format!("{count} articles"),
    }
}

/// Who wrote a piece, as a reader is told it.
pub fn byline(author: &str) -> String {
    if author.is_empty() { NO_AUTHOR.into() } else { author.into() }
}

/// How long a piece is; nothing where that is not known.
pub fn length(words: u32) -> String {
    if words == 0 { String::new() } else { format!("{words} words") }
}

/// The sources that picked an article, each by this name of it; nothing where none did but the one it appeared in.
pub fn pickers(entry: &Entry, name: fn(Source) -> &'static str) -> String {
    let others = entry.picked.iter().filter(|source| source.title() != entry.place());
    let names: Vec<&str> = others.map(|source| name(*source)).collect();
    if names.is_empty() { String::new() } else { format!("via {}", names.join(", ")) }
}

/// An article as every list shows it: where and when it appeared, how far it is read, its title, who wrote it, how long it is, whether it has a brief, and who picked it.
pub fn article(entry: &Entry) -> Row {
    let (detail, far) = match entry.progress {
        Progress::Unread => ("Unread".into(), None),
        Progress::Begun(_, far) => (format!("{far} %"), Some(far)),
        Progress::Read => ("Finished".into(), Some(100)),
    };
    let brief = if entry.has_brief { "brief" } else { "" };
    let under = [byline(&entry.author), length(entry.words), brief.into(), pickers(entry, Source::short)];
    Row {
        over: [entry.place(), &entry.published].map(String::from).into(),
        under: under.into(),
        far,
        ..Row::new(&entry.title, &detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::library::Position;

    #[test]
    fn article_names_who_picked_it() {
        let entry = |publication: &str| Entry {
            source: "3quarks".into(),
            publication: publication.into(),
            picked: [Source::ThreeQuarks, Source::ArtsLetters].into(),
            ..Entry::default()
        };
        assert_eq!(pickers(&entry("Time"), Source::title), "via 3 Quarks Daily, Arts & Letters Daily");
        assert_eq!(pickers(&entry(""), Source::short), "via A&L Daily", "not by the one it is shown to be of");
        let index = Index { entries: [entry("Time")].into() };
        assert_eq!(
            (count(&index, Source::ArtsLetters), count(&index, Source::Aeon)),
            ("1 article".into(), "0 articles".into())
        );
    }

    #[test]
    fn article_tells_the_same_facts_however_far_it_is_read() {
        let entry = |progress| Entry {
            source: "aeon".into(),
            title: "A Piece".into(),
            published: "2026-12-14".into(),
            words: 3420,
            progress,
            ..Entry::default()
        };
        let [unread, begun, read] =
            [Progress::Unread, Progress::Begun(Position::default(), 37), Progress::Read].map(|at| article(&entry(at)));
        assert_eq!((unread.detail.as_str(), unread.far), ("Unread", None));
        assert_eq!((begun.detail.as_str(), begun.far), ("37 %", Some(37)));
        assert_eq!((read.detail.as_str(), read.far), ("Finished", Some(100)));
        for row in [unread, begun, read] {
            assert_eq!(row.over, ["Aeon", "2026-12-14"]);
            assert_eq!(row.under, ["No byline", "3420 words", "", ""], "one without an author says so");
        }
    }
}
