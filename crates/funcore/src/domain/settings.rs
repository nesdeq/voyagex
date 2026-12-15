use alloc::format;
use alloc::string::String;

use crate::base::lines;
use crate::base::time::Zone;
use crate::domain::power::{BOOT_LIGHT, MOST_LIGHT};

const THEME: &str = "theme";
const SIZE: &str = "size";
const LIGHT: &str = "light";
const ZONE: &str = "zone";
const MODEL: &str = "model";
const EFFORT: &str = "effort";
const LANGUAGE: &str = "language";
/// The place of 10 pt among the text sizes.
const DEFAULT_SIZE: usize = 1;
/// How many text sizes there are.
pub const SIZES: usize = 5;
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
    Night,
    Mac,
}

impl Theme {
    pub const ALL: [Self; 5] = [Self::Book, Self::Newspaper, Self::Terminal, Self::Night, Self::Mac];

    /// The word the settings file names the theme by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Newspaper => "newspaper",
            Self::Terminal => "terminal",
            Self::Night => "night",
            Self::Mac => "mac",
        }
    }

    /// The theme's name as a reader is shown it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Book => "Book",
            Self::Newspaper => "Newspaper",
            Self::Terminal => "Terminal",
            Self::Night => "Night",
            Self::Mac => "Classic Mac",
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
        }
    }
}

impl Settings {
    /// The settings of a file's text; what it does not name, or names in a form that is not read, is as at first.
    pub fn parse(text: &str) -> Self {
        let value = |key: &str| lines::pairs(text).find(|(name, _)| *name == key).map(|(_, value)| value);
        let first = Self::default();
        Self {
            theme: value(THEME)
                .and_then(|name| Theme::ALL.into_iter().find(|theme| theme.name() == name))
                .unwrap_or(first.theme),
            size: value(SIZE).and_then(|size| size.parse().ok()).filter(|size| *size < SIZES).unwrap_or(first.size),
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
        }
    }

    /// The settings file's text.
    pub fn write(&self) -> String {
        let zone = if self.zone_rule.is_empty() { String::new() } else { format!("{ZONE} {}\n", self.zone_rule) };
        format!(
            "{THEME} {}\n{SIZE} {}\n{LIGHT} {}\n{zone}{MODEL} {}\n{EFFORT} {}\n{LANGUAGE} {}\n",
            self.theme.name(),
            self.size,
            self.light,
            self.model,
            self.effort,
            self.language.name()
        )
    }

    pub fn zone(&self) -> Zone {
        Zone::parse(&self.zone_rule).unwrap_or(Zone::UTC)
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
        };
        let text = settings.write();
        assert_eq!(
            text,
            format!(
                "theme terminal\nsize 3\nlight 2047\nzone {RULE}\nmodel gpt-6.3-astra\neffort max\nlanguage German\n"
            ),
            "a line a setting"
        );
        assert_eq!(Settings::parse(&text), settings, "the file reads back as what wrote it");
        assert_eq!(settings.zone(), Zone::parse(RULE).expect("a rule"), "the zone its rule gives");
    }

    #[test]
    fn what_is_not_read_is_as_at_first() {
        let first = Settings::default();
        assert_eq!(Settings::parse(""), first, "no file");
        assert_eq!((first.theme, first.size, first.zone()), (Theme::Book, 1, Zone::UTC), "Book at 10 pt in UTC");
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
            Settings::parse("effort none\nlanguage Latin\n"),
            first,
            "an effort and a language that are not taken"
        );
        assert_eq!(Settings::parse("zone Europe/Berlin\n").zone(), Zone::UTC, "a name is no rule");
        assert_eq!(
            first.write(),
            "theme book\nsize 1\nlight 512\nmodel gpt-6.1-terra\neffort high\nlanguage English\n"
        );
    }
}
