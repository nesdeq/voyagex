use crate::base::lines;
use crate::base::time::Zone;

const ZONE: &str = "zone";

/// What the owner has chosen, as the settings file keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub zone: Zone,
}

impl Settings {
    /// The settings of a file's text; what it does not name, or names in a form that is not read, is as at first.
    pub fn parse(text: &str) -> Self {
        let value = |key: &str| lines::pairs(text).find(|(name, _)| *name == key).map(|(_, value)| value);
        Self { zone: value(ZONE).and_then(Zone::parse).unwrap_or(Zone::UTC) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_of_the_file() {
        let rule = "CET-1CEST,M3.5.0,M10.5.0/3";
        assert_eq!(
            Settings::parse(&format!("zone {rule}\n")).zone,
            Zone::parse(rule).expect("a rule"),
            "the zone it names"
        );
        assert_eq!(Settings::parse("").zone, Zone::UTC, "no file is UTC");
        assert_eq!(Settings::parse("zone Europe/Berlin\n").zone, Zone::UTC, "a name is no rule");
    }
}
