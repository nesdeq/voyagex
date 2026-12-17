use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::domain::archive::Line;
use crate::domain::library::{Entry, Index, Progress};
use crate::domain::sources::Source;
use crate::ui::elements::BETWEEN;
use crate::ui::screens::menu::Row;

const NO_AUTHOR: &str = "No byline";
const HIDDEN: &str = "Hidden";

/// So many of what one is called, as a reader is told it.
pub fn counted(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

/// How many articles a source brought or picked.
pub fn count(index: &Index, source: Source) -> String {
    counted(index.entries.iter().filter(|entry| entry.is_from(source)).count(), "article")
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

/// How far an article is read; nothing of one that was never opened.
fn progress(entry: &Entry) -> String {
    match entry.progress {
        Progress::Unread => String::new(),
        Progress::Begun(_, far) => format!("{far} %"),
        Progress::Read => "Finished".into(),
    }
}

/// An article as every list to read from shows it: where and when it appeared, how far it is read, its title, who wrote it, how long it is, whether it has a brief, and who picked it.
pub fn article(entry: &Entry) -> Row {
    let brief = if entry.has_brief { "brief" } else { "" };
    let under = [byline(&entry.author), length(entry.words), brief.into(), pickers(entry, Source::short)];
    let onward = if matches!(entry.progress, Progress::Begun(..)) { "Continue at " } else { "" };
    Row {
        is_entry: true,
        over: [entry.place(), &entry.published].map(String::from).into(),
        under: under.into(),
        is_done: entry.progress == Progress::Read,
        ..Row::new(&entry.title, &[onward, &progress(entry)].concat())
    }
}

/// A piece of an archive that is not here yet as its list shows it, in the place of the article it will be. Who wrote one whose list names nobody may stand on its page.
pub fn piece(line: &Line) -> Row {
    let (over, under) = line.facts();
    Row { is_entry: true, over: over.into(), said: line.said.clone(), under: under.into(), ..Row::new(&line.title, "") }
}

/// An article as the page that manages them shows it: as any list does, with a mark to tick, and in short whether it is hidden and how far it is read.
pub fn managed(entry: &Entry, is_ticked: bool) -> Row {
    let (hidden, far) = (if entry.is_hidden { HIDDEN } else { "" }, progress(entry));
    let between = if hidden.is_empty() || far.is_empty() { "" } else { BETWEEN };
    Row { mark: Some(is_ticked), detail: [hidden, between, &far].concat(), ..article(entry) }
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
        let entries = [Progress::Unread, Progress::Begun(Position::default(), 37), Progress::Read].map(entry);
        let rows = entries.each_ref().map(article);
        let told = rows.each_ref().map(|row| (row.detail.as_str(), row.is_done));
        assert_eq!(told, [("", false), ("Continue at 37 %", false), ("Finished", true)]);
        for row in rows {
            assert_eq!(row.over, ["Aeon", "2026-12-14"]);
            assert_eq!(row.under, ["No byline", "3420 words", "", ""], "one without an author says so");
        }
        for (entry, far) in entries.iter().zip(["", "37 %", "Finished"]) {
            let expected = Row { mark: Some(true), detail: far.into(), ..article(entry) };
            assert_eq!(managed(entry, true), expected, "where they are ticked too");
        }
        let hidden = entries.map(|entry| managed(&Entry { is_hidden: true, ..entry }, false).detail);
        assert_eq!(hidden, ["Hidden", "Hidden \u{B7} 37 %", "Hidden \u{B7} Finished"], "and told to be hidden");
    }
}
