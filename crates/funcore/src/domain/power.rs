/// The seconds without an input after which the Kindle sleeps: the idle time of Amazon's own power daemon.
pub const IDLE_SECONDS: u64 = 600;
/// The time of day, hours and minutes on the zone's clocks, the edition is fetched at.
pub const EDITION: (i64, i64) = (6, 30);
/// The frontlight's level after a boot, and its brightest.
pub const BOOT_LIGHT: u16 = 512;
pub const MOST_LIGHT: u16 = 4095;
/// The CPU governor Amazon's own configuration names.
pub const GOVERNOR: &str = "ondemand";

/// The limits of Amazon's boot, below which the Kindle does not run.
const LEAST_PERCENT: u32 = 4;
const LEAST_MILLIVOLTS: u32 = 3460;

/// The light's level for a place on a slider of a width: the square of the way along it, so that even steps of the finger look like even steps of light.
pub fn light_at(place: i32, width: i32) -> u16 {
    let (place, width) = (i64::from(place.clamp(0, width)), i64::from(width.max(1)));
    (i64::from(MOST_LIGHT) * place * place / (width * width)) as u16
}

/// The place on a slider of a width that stands for a level of light.
pub fn place_of(level: u16, width: i32) -> i32 {
    let squared = u64::from(level.min(MOST_LIGHT)) * (width.max(0) as u64).pow(2) / u64::from(MOST_LIGHT);
    squared.isqrt() as i32
}

/// Whether the charger's `connected` file tells of a cable.
pub fn is_cabled(connected: &str) -> bool {
    connected.trim() == "1"
}

/// What the battery and the charger report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    pub percent: u32,
    pub millivolts: u32,
    pub is_cabled: bool,
}

impl Supply {
    /// Reads the battery's `uevent` file and the charger's `connected` file.
    pub fn parse(battery: &str, cable: &str) -> Option<Self> {
        let field = |name: &str| {
            let (_, value) = battery.lines().filter_map(|line| line.split_once('=')).find(|(key, _)| *key == name)?;
            value.trim().parse().ok()
        };
        Some(Self {
            percent: field("POWER_SUPPLY_CAPACITY")?,
            millivolts: field("POWER_SUPPLY_VOLTAGE_NOW")?,
            is_cabled: is_cabled(cable),
        })
    }

    /// Whether the battery is too low to go on and nothing charges it.
    pub fn is_spent(&self) -> bool {
        !self.is_cabled && (self.percent < LEAST_PERCENT || self.millivolts < LEAST_MILLIVOLTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATTERY: &str = "POWER_SUPPLY_NAME=max77696-battery\nPOWER_SUPPLY_STATUS=Full\nPOWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_VOLTAGE_AVG=4319\nPOWER_SUPPLY_CAPACITY=99\n";

    #[test]
    fn supply_of_the_kindle_files() {
        let supply = Supply::parse(BATTERY, "1\n").expect("the files as the Kindle writes them");
        assert_eq!(supply, Supply { percent: 99, millivolts: 4318, is_cabled: true }, "each value from its line");
        assert_eq!(Supply::parse("POWER_SUPPLY_CAPACITY=99\n", "0\n"), None, "a file without the voltage is not read");
    }

    #[test]
    fn slider_sets_the_light_by_its_square() {
        assert_eq!((light_at(0, 800), light_at(800, 800)), (0, MOST_LIGHT), "dark at its start, brightest at its end");
        assert_eq!(light_at(400, 800), 1023, "half the way is a quarter of the light");
        assert_eq!(
            (light_at(-5, 800), light_at(900, 800)),
            (0, MOST_LIGHT),
            "a place off the slider is its nearest end"
        );
        assert_eq!(place_of(1023, 800), 399, "the level's place reads back to the pixel below");
        assert_eq!((place_of(0, 800), place_of(MOST_LIGHT, 800)), (0, 800));
    }

    #[test]
    fn spent_below_the_limits_of_the_boot() {
        let full = Supply { percent: 99, millivolts: 4318, is_cabled: false };
        assert!(!full.is_spent(), "a full battery");
        assert!(!Supply { percent: 4, millivolts: 3460, ..full }.is_spent(), "at the limits it still runs");
        assert!(Supply { percent: 3, ..full }.is_spent(), "below 4 percent");
        assert!(Supply { millivolts: 3459, ..full }.is_spent(), "below 3460 mV");
        assert!(!Supply { percent: 0, is_cabled: true, ..full }.is_spent(), "on the cable it charges");
    }
}
