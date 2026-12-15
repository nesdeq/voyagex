use alloc::format;
use alloc::string::String;

use crate::base::lines;
use crate::base::time::Zone;

const THEME: &str = "theme";
const SIZE: &str = "size";
const ZONE: &str = "zone";
/// The place of 10 pt among the text sizes.
const DEFAULT_SIZE: usize = 1;
/// How many text sizes there are.
pub const SIZES: usize = 5;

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
}

/// What the owner has chosen, as the settings file keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    /// The text size's place among the sizes, smallest first.
    pub size: usize,
    /// The POSIX TZ rule of the owner's clocks; empty is UTC.
    pub zone_rule: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::default(), size: DEFAULT_SIZE, zone_rule: String::new() }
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
            zone_rule: value(ZONE).map(String::from).unwrap_or(first.zone_rule),
        }
    }

    /// The settings file's text.
    pub fn write(&self) -> String {
        let zone = if self.zone_rule.is_empty() { String::new() } else { format!("{ZONE} {}\n", self.zone_rule) };
        format!("{THEME} {}\n{SIZE} {}\n{zone}", self.theme.name(), self.size)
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
        let settings = Settings { theme: Theme::Terminal, size: 3, zone_rule: RULE.into() };
        let text = settings.write();
        assert_eq!(text, format!("theme terminal\nsize 3\nzone {RULE}\n"), "a line a setting");
        assert_eq!(Settings::parse(&text), settings, "the file reads back as what wrote it");
        assert_eq!(settings.zone(), Zone::parse(RULE).expect("a rule"), "the zone its rule gives");
    }

    #[test]
    fn what_is_not_read_is_as_at_first() {
        let first = Settings::default();
        assert_eq!(Settings::parse(""), first, "no file");
        assert_eq!((first.theme, first.size, first.zone()), (Theme::Book, 1, Zone::UTC), "Book at 10 pt in UTC");
        assert_eq!(Settings::parse("theme sepia\nsize 9\n"), first, "a theme and a size that do not exist");
        assert_eq!(Settings::parse("zone Europe/Berlin\n").zone(), Zone::UTC, "a name is no rule");
        assert_eq!(first.write(), "theme book\nsize 1\n", "no zone line for UTC");
    }
}
