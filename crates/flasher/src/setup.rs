use std::io::{self, BufRead, Write};
use std::os::fd::AsRawFd;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, mem};

use voyagex_funcore::base::time::Zone;
use voyagex_funcore::domain::brief;
use voyagex_funcore::domain::settings::{SETTINGS, Settings};
use voyagex_funcore::net::wpa::{self, Network};
use voyagex_funcore::session;

use crate::port::Port;
use crate::push;

/// The computer's zone file, whose last line is the zone's POSIX TZ rule.
const ZONE_FILE: &str = "/etc/localtime";

/// The path on the Kindle of what lies in voyagex's home.
pub fn home(path: &str) -> String {
    format!("{}/{path}", session::HOME)
}

/// Reads a line from the terminal without showing it; from a pipe it is just read.
fn secret(prompt: &str) -> io::Result<String> {
    let stdin = io::stdin();
    // SAFETY: all zeroes is a `termios`, and the calls only read or fill the one handed to them.
    let shown = unsafe {
        let mut settings: libc::termios = mem::zeroed();
        (libc::tcgetattr(stdin.as_raw_fd(), &mut settings) == 0).then_some(settings)
    };
    if let Some(mut hidden) = shown {
        eprint!("{prompt}");
        io::stderr().flush()?;
        hidden.c_lflag &= !libc::ECHO;
        // SAFETY: as above.
        unsafe { libc::tcsetattr(stdin.as_raw_fd(), libc::TCSANOW, &hidden) };
    }
    let mut line = String::new();
    let read = stdin.lock().read_line(&mut line);
    if let Some(shown) = shown {
        // SAFETY: as above.
        unsafe { libc::tcsetattr(stdin.as_raw_fd(), libc::TCSANOW, &shown) };
        eprintln!();
    }
    read.map(|_| line.trim_end_matches(['\r', '\n']).to_owned())
}

/// Lists the networks the Kindle knows, adds one with the passphrase it asks for, or forgets one.
pub fn wifi(port: &mut Port, words: &[String]) -> io::Result<bool> {
    let path = home(wpa::SECRETS);
    let known = wpa::networks(&push::read(port, &path)?);
    let networks = match words {
        [verb] if verb == "list" => {
            known.iter().for_each(|network| println!("{}", network.ssid));
            return Ok(true);
        }
        [verb, name @ ..] if verb == "add" && !name.is_empty() => {
            let ssid = name.join(" ");
            let passphrase = secret(&format!("passphrase of {ssid} (empty for an open network): "))?;
            let network = Network { ssid, passphrase };
            if !network.can_be_joined() {
                return Err(io::Error::other(wpa::NO_PASSPHRASE));
            }
            wpa::with(known, network)
        }
        [verb, name @ ..] if verb == "forget" && !name.is_empty() => wpa::without(known, &name.join(" ")),
        _ => return Ok(false),
    };
    push::write(port, wpa::secrets(&networks).as_bytes(), &path)?;
    Ok(true)
}

/// Asks for the OpenAI key and keeps it.
pub fn openai(port: &mut Port) -> io::Result<()> {
    let key = secret("OpenAI API key: ")?;
    if key.is_empty() {
        return Err(io::Error::other("no key was given"));
    }
    push::write(port, format!("{key}\n").as_bytes(), &home(brief::KEY))?;
    println!("kept: a key of {} characters", key.len());
    Ok(())
}

/// Sets the Kindle's clocks to the computer's and keeps the computer's zone in the Kindle's settings.
pub fn clock(port: &mut Port) -> io::Result<()> {
    let file = fs::read(ZONE_FILE)?;
    let mut lines = file.rsplit(|byte| *byte == b'\n');
    let rule = lines.nth(1).and_then(|line| std::str::from_utf8(line).ok()).unwrap_or_default();
    if Zone::parse(rule).is_none() {
        return Err(io::Error::other(format!("{ZONE_FILE}: its rule {rule:?} is of a form that is not read")));
    }
    let path = home(SETTINGS);
    let mut settings = Settings::parse(&push::read(port, &path)?);
    settings.zone_rule = rule.into();
    push::write(port, settings.write().as_bytes(), &path)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_secs();
    port.shell(&format!("date -u -s @{now} > /dev/null && hwclock -u -w && date -u '+%Y-%m-%d %H:%M:%S UTC'"))?
        .iter()
        .for_each(|line| println!("{line}, zone {rule}"));
    Ok(())
}
