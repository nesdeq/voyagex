use std::path::Path;
use std::{fs, io};

use voyagex_funcore::domain::power::is_cabled;

use crate::sys;

const LIGHT: &str = "/sys/class/backlight/max77696-bl/brightness";
const ALARM: &str = "/sys/class/rtc/rtc0/wakealarm";
/// A time that has passed, which the kernel takes as no alarm.
const NO_ALARM: &str = "0";
const STATE: &str = "/sys/power/state";
const TO_RAM: &str = "mem";
const BATTERY: &str = "/sys/class/power_supply/max77696-battery/uevent";
const CABLE: &str = "/sys/devices/system/wario_charger/wario_charger0/connected";
const GOVERNOR: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";
/// The green lamp of the power key.
const LAMP: &str = "/sys/bus/platform/devices/max77696-leds.0/ctrl";
const LAMP_OFF: &str = "0";

fn write(path: &str, value: &str) -> io::Result<()> {
    let path = Path::new(path);
    fs::write(path, value).map_err(sys::at(path))
}

fn read(path: &str) -> io::Result<String> {
    let path = Path::new(path);
    fs::read_to_string(path).map_err(sys::at(path))
}

/// Sets the frontlight's level, of 4095.
pub fn set_light(level: u16) -> io::Result<()> {
    write(LIGHT, &level.to_string())
}

/// Sets the alarm that wakes the Kindle to a second of UTC; the kernel refuses one while another stands.
pub fn set_alarm(utc: i64) -> io::Result<()> {
    write(ALARM, NO_ALARM)?;
    write(ALARM, &utc.to_string())
}

/// Suspends to RAM and returns once the Kindle is awake again.
pub fn suspend() -> io::Result<()> {
    // Off the cable the kernel lights the lamp at a press of the power key, and a suspend cancels its putting it out 2 s later; on the cable the lamp tells of the charge.
    if sys::report(read(CABLE)).is_some_and(|connected| !is_cabled(&connected)) {
        sys::report(write(LAMP, LAMP_OFF));
    }
    write(STATE, TO_RAM)
}

/// The battery's report and whether a cable is plugged in, as the kernel's files tell them.
pub fn supply() -> io::Result<(String, String)> {
    Ok((read(BATTERY)?, read(CABLE)?))
}

pub fn set_governor(name: &str) -> io::Result<()> {
    write(GOVERNOR, name)
}
