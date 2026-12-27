use alloc::format;
use alloc::string::String;

use crate::base::lines;
use crate::base::time::{MONDAY, Zone};
use crate::domain::library::Section;
use crate::domain::power::{BOOT_LIGHT, EDITION, MOST_LIGHT};
use crate::gfx::face::{MEDIUM, TEXT_POINTS};

/// The path in the home of the settings.
pub const SETTINGS: &str = "state/settings";
const THEME: &str = "theme";
const SIZE: &str = "size";
const LIGHT: &str = "light";
const ZONE: &str = "zone";
const MODEL: &str = "model";
const EFFORT: &str = "effort";
const LANGUAGE: &str = "language";
const SECTION: &str = "section";
const TIDIED: &str = "tidied";
/// The names of the text sizes, the smallest first, and the place of the one a reader begins with.
pub const SIZE_NAMES: [&str; SIZES] = ["Smallest", "Small", "Medium", "Large", "Largest"];
const DEFAULT_SIZE: usize = MEDIUM;
/// How many text sizes there are.
pub const SIZES: usize = TEXT_POINTS.len();
/// The model that writes the briefs unless another is chosen.
pub const DEFAULT_MODEL: &str = "gpt-6.1-terra";
/// How hard a model may think about a brief: the efforts the default model takes besides none, the lightest first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const DEFAULT_EFFORT: &str = "high";

/// The look the owner reads in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Book,
    Newspaper,
    Terminal,
    Mac,
    Swiss,
    Deco,
    Comic,
}

impl Theme {
    pub const ALL: [Self; 7] =
        [Self::Book, Self::Newspaper, Self::Terminal, Self::Mac, Self::Swiss, Self::Deco, Self::Comic];

    /// The word the settings file names the theme by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Newspaper => "newspaper",
            Self::Terminal => "terminal",
            Self::Mac => "mac",
            Self::Swiss => "swiss",
            Self::Deco => "deco",
            Self::Comic => "comic",
        }
    }

    /// The theme's name as a reader is shown it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Book => "Book",
            Self::Newspaper => "Newspaper",
            Self::Terminal => "Terminal",
            Self::Mac => "Classic Mac",
            Self::Swiss => "Swiss",
            Self::Deco => "Art Deco",
            Self::Comic => "Comic",
        }
    }
}

/// The language a brief is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    German,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::German];

    /// The language's name, as the settings file and the brief's prompt have it.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "German",
        }
    }
}

/// What the owner has chosen, as the settings file keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    /// The text size's place among the sizes, smallest first.
    pub size: usize,
    /// The frontlight's level, of 4095.
    pub light: u16,
    /// The POSIX TZ rule of the owner's clocks; empty is UTC.
    pub zone_rule: String,
    /// The model that writes the briefs, how hard it thinks, and in which language it writes.
    pub model: String,
    pub effort: &'static str,
    pub language: Language,
    /// The section of the front page that is open.
    pub section: Section,
    /// Where the finished articles are to be hidden every Monday, when that was last done or else chosen, in seconds of UTC.
    pub tidied: Option<i64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            size: DEFAULT_SIZE,
            light: BOOT_LIGHT,
            zone_rule: String::new(),
            model: DEFAULT_MODEL.into(),
            effort: DEFAULT_EFFORT,
            language: Language::default(),
            section: Section::default(),
            tidied: None,
        }
    }
}

impl Settings {
    /// The settings of a file's text; what it does not name, or names in a form that is not read, is as at first.
    pub fn parse(text: &str) -> Self {
        let value = |key: &str| lines::value(text, key);
        let first = Self::default();
        Self {
            theme: value(THEME)
                .and_then(|name| Theme::ALL.into_iter().find(|theme| theme.name() == name))
                .unwrap_or(first.theme),
            size: value(SIZE).and_then(|size| SIZE_NAMES.iter().position(|name| *name == size)).unwrap_or(first.size),
            light: value(LIGHT)
                .and_then(|level| level.parse().ok())
                .filter(|level| *level <= MOST_LIGHT)
                .unwrap_or(first.light),
            zone_rule: value(ZONE).map(String::from).unwrap_or(first.zone_rule),
            model: value(MODEL).filter(|model| !model.is_empty()).map(String::from).unwrap_or(first.model),
            effort: value(EFFORT)
                .and_then(|name| EFFORTS.into_iter().find(|effort| *effort == name))
                .unwrap_or(first.effort),
            language: value(LANGUAGE)
                .and_then(|name| Language::ALL.into_iter().find(|language| language.name() == name))
                .unwrap_or(first.language),
            section: value(SECTION).and_then(Section::of_title).unwrap_or(first.section),
            tidied: value(TIDIED).and_then(|moment| moment.parse().ok()),
        }
    }

    /// The settings file's text.
    pub fn write(&self) -> String {
        let zone = if self.zone_rule.is_empty() { String::new() } else { format!("{ZONE} {}\n", self.zone_rule) };
        let tidied = self.tidied.map_or(String::new(), |moment| format!("{TIDIED} {moment}\n"));
        format!(
            "{THEME} {}\n{SIZE} {}\n{LIGHT} {}\n{zone}{MODEL} {}\n{EFFORT} {}\n{LANGUAGE} {}\n{SECTION} {}\n{tidied}",
            self.theme.name(),
            SIZE_NAMES[self.size.min(SIZES - 1)],
            self.light,
            self.model,
            self.effort,
            self.language.name(),
            self.section.title()
        )
    }

    pub fn zone(&self) -> Zone {
        Zone::parse(&self.zone_rule).unwrap_or(Zone::UTC)
    }

    /// Whether the finished articles are to be hidden: a Monday's edition time has come since they last were.
    pub fn is_tidying_due(&self, now: i64) -> bool {
        let (hour, minute) = EDITION;
        self.tidied.is_some_and(|last| last < self.zone().last_on(now, MONDAY, hour, minute))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

    #[test]
    fn file_round_trip() {
        let settings = Settings {
            theme: Theme::Terminal,
            size: 3,
            light: 2047,
            zone_rule: RULE.into(),
            model: "gpt-6.3-astra".into(),
            effort: "max",
            language: Language::German,
            section: Section::Archives,
            tidied: Some(1_797_352_861),
        };
        let text = settings.write();
        assert_eq!(
            text,
            format!(
                "theme terminal\nsize Large\nlight 2047\nzone {RULE}\nmodel gpt-6.3-astra\neffort max\nlanguage German\nsection Aggregators & Archives\ntidied 1797352861\n"
            ),
            "a line a setting"
        );
        assert_eq!(Settings::parse(&text), settings, "the file reads back as what wrote it");
        assert_eq!(settings.zone(), Zone::parse(RULE).expect("a rule"), "the zone its rule gives");
    }

    #[test]
    fn finished_articles_are_hidden_once_a_week() {
        // 2026-12-15 16:41:01 UTC, a Tuesday, and the Monday after it at 06:30 in Central Europe.
        let (tuesday, monday) = (1_797_352_861, 1_797_831_000);
        let is_due = |tidied: Option<i64>, now: i64| {
            Settings { zone_rule: RULE.into(), tidied, ..Settings::default() }.is_tidying_due(now)
        };
        assert!(!is_due(None, monday), "never unless it is chosen");
        assert!(!is_due(Some(tuesday), tuesday + 60), "not at once when it is");
        assert_eq!([monday - 1, monday].map(|now| is_due(Some(tuesday), now)), [false, true], "but on Monday");
        assert!(is_due(Some(tuesday), monday + 3 * 86_400), "or at the first chance after it");
        assert!(!is_due(Some(monday), monday + 6 * 86_400), "and then not before the next");
    }

    #[test]
    fn what_is_not_read_is_as_at_first() {
        let first = Settings::default();
        assert_eq!(Settings::parse(""), first, "no file");
        assert_eq!((first.theme, SIZE_NAMES[first.size], first.zone()), (Theme::Book, "Medium", Zone::UTC));
        assert_eq!(
            (first.model.as_str(), first.effort, first.language),
            (DEFAULT_MODEL, "high", Language::English),
            "briefs by the default model, thinking hard, in English"
        );
        assert_eq!(
            Settings::parse("theme sepia\nsize 9\nlight 5000\n"),
            first,
            "a theme, a size and a light that do not exist"
        );
        assert_eq!(first.light, 512, "the light as a boot leaves it");
        assert_eq!(
            Settings::parse("effort none\nlanguage Latin\nsection Sport\ntidied never\n"),
            first,
            "an effort, a language, a section and a moment that are not taken"
        );
        assert_eq!(Settings::parse("zone Europe/Berlin\n").zone(), Zone::UTC, "a name is no rule");
        assert_eq!(
            first.write(),
            "theme book\nsize Medium\nlight 512\nmodel gpt-6.1-terra\neffort high\nlanguage English\nsection Magazines & Digests\n"
        );
    }
}
