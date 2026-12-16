use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::domain::archive::{Line, Look};
use crate::domain::brief::{self, Models, Request};
use crate::domain::edition::{self, Fetch};
use crate::domain::library;
use crate::domain::networks::{Join, Scan};
use crate::domain::sources::Source;
use crate::domain::work::Work;
use crate::net::wpa::Network;
use crate::session;

/// Work on the network the interface has run beside it, one piece at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// An edition's fetch.
    Fetch,
    /// The brief of the article at this path.
    Brief(String),
    /// The networks in reach.
    Scan,
    /// Whether this network takes the Kindle in.
    Join(Network),
    /// The models that write briefs.
    Models,
    /// The shelf of an archive at this address.
    Shelf(String),
    /// An archive's piece of this line.
    Piece(Source, Line),
}

impl Job {
    /// The paths from the home of the files the work begins with, in the order `work` takes their texts.
    pub fn files(&self) -> Vec<&str> {
        match self {
            Self::Fetch | Self::Piece(..) => vec![edition::FEEDS, session::SETTINGS, library::INDEX],
            Self::Brief(path) => vec![brief::KEY, session::SETTINGS, path],
            Self::Scan | Self::Join(_) | Self::Shelf(_) => Vec::new(),
            Self::Models => vec![brief::KEY],
        }
    }

    /// The work, from the texts of its files, for a panel of a width.
    pub fn work(&self, texts: &[String], width: usize) -> Box<dyn Work + Send> {
        let text = |at: usize| texts.get(at).map_or("", String::as_str);
        match self {
            Self::Fetch => Box::new(Fetch::new(text(0), text(1), text(2), width)),
            Self::Piece(source, line) => Box::new(Fetch::piece(*source, line, text(0), text(1), text(2), width)),
            Self::Shelf(url) => Box::new(Look::new(url)),
            Self::Brief(path) => Box::new(Request::new(text(0), text(1), text(2), path)),
            Self::Scan => Box::new(Scan::default()),
            Self::Join(network) => Box::new(Join::new(network.clone())),
            Self::Models => Box::new(Models::new(text(0))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work::{Outcome, Step};

    #[test]
    fn work_begins_with_its_files() {
        let cafe = Network { ssid: "Cafe".into(), passphrase: String::new() };
        let article = String::from("library/aeon/a.md");
        let kept = vec!["state/feeds", "state/settings", "state/index"];
        for (job, files, asked) in [
            (Job::Fetch, kept.clone(), Step::Join),
            (Job::Piece(Source::Typewriter, Line::default()), kept, Step::Join),
            (Job::Shelf("https://tetw.org/menu".into()), vec![], Step::Join),
            (Job::Brief(article.clone()), vec!["secrets/openai", "state/settings", article.as_str()], Step::Join),
            (Job::Scan, vec![], Step::Scan),
            (Job::Join(cafe.clone()), vec![], Step::Try(cafe)),
            (Job::Models, vec!["secrets/openai"], Step::Join),
        ] {
            assert_eq!(job.files(), files);
            let mut work = job.work(&vec![String::from("text"); files.len()], 1072);
            assert_eq!(work.step(Outcome::Begun).last(), Some(&asked), "what {job:?} asks of Wi-Fi first");
        }
    }
}
