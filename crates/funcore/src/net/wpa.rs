use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The path in the home of the networks' names and passphrases.
pub const SECRETS: &str = "secrets/networks";
/// The directory `wpa_supplicant` keeps its control socket in, as the configuration names it.
pub const CONTROL: &str = "/var/run/wpa_supplicant";
/// The requests of the control socket: to be sent the events, and to look for networks.
pub const ATTACH: &str = "ATTACH";
pub const SCAN: &str = "SCAN";
pub const SCAN_RESULTS: &str = "SCAN_RESULTS";
const FIELD: char = '\t';
/// The flags of a network that asks for a key.
const KEYED: [&str; 2] = ["WPA", "WEP"];
/// The hardware address the interface shows until the driver has started the chip.
const NO_ADDRESS: &str = "00:00:00:00:00:00";

/// Whether the driver is ready, by the interface's hardware address: the test of Amazon's own scripts.
pub fn is_ready(address: &str) -> bool {
    !matches!(address.trim(), "" | NO_ADDRESS)
}

/// A network the Kindle may join; one without a passphrase is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    pub passphrase: String,
}

/// The networks of the secrets file: a line each, the name, a tab, the passphrase.
pub fn networks(secrets: &str) -> Vec<Network> {
    let network = |line: &str| {
        let (ssid, passphrase) = line.split_once(FIELD).unwrap_or((line, ""));
        (!ssid.is_empty()).then(|| Network { ssid: ssid.into(), passphrase: passphrase.into() })
    };
    secrets.lines().filter_map(network).collect()
}

/// The secrets file of these networks.
pub fn secrets(networks: &[Network]) -> String {
    networks.iter().map(|network| format!("{}{FIELD}{}\n", network.ssid, network.passphrase)).collect()
}

/// The networks with one added in place of any of its name.
pub fn with(mut networks: Vec<Network>, added: Network) -> Vec<Network> {
    networks.retain(|network| network.ssid != added.ssid);
    networks.push(added);
    networks
}

/// The configuration `wpa_supplicant` joins any of the networks with; each name is written as hexadecimal, which takes every byte.
pub fn config(networks: &[Network]) -> String {
    let mut text = format!("ctrl_interface={CONTROL}\n");
    for network in networks {
        let ssid: String = network.ssid.bytes().map(|byte| format!("{byte:02x}")).collect();
        let key = match network.passphrase.is_empty() {
            true => "key_mgmt=NONE".into(),
            false => format!("psk=\"{}\"", network.passphrase),
        };
        text += &format!("network={{\n\tssid={ssid}\n\tscan_ssid=1\n\t{key}\n}}\n");
    }
    text
}

/// What `wpa_supplicant` tells of on its control socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The link to a network stands.
    Connected,
    Disconnected,
    /// A scan has ended and its results can be asked for.
    Scanned,
    /// A network refused the passphrase.
    WrongKey,
    Other,
}

/// The event of a message like `<3>CTRL-EVENT-CONNECTED - Connection to ... completed`.
pub fn event(message: &str) -> Event {
    let text = message.split_once('>').map_or(message, |(_, text)| text);
    let begins = |name: &str| text.starts_with(name);
    if begins("CTRL-EVENT-CONNECTED") {
        Event::Connected
    } else if begins("CTRL-EVENT-SSID-TEMP-DISABLED") && text.contains("WRONG_KEY") {
        Event::WrongKey
    } else if begins("CTRL-EVENT-DISCONNECTED") {
        Event::Disconnected
    } else if begins("CTRL-EVENT-SCAN-RESULTS") {
        Event::Scanned
    } else {
        Event::Other
    }
}

/// A network a scan has seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub ssid: String,
    /// The signal's level in dBm.
    pub level: i32,
    pub is_keyed: bool,
}

/// The networks of a scan's results, the strongest first, each name once: lines of address, frequency, level, flags and name.
pub fn seen(results: &str) -> Vec<Seen> {
    let network = |line: &str| {
        let mut fields = line.split(FIELD);
        let (_, _, level, flags, ssid) =
            (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let is_keyed = KEYED.iter().any(|flag| flags.contains(flag));
        (!ssid.is_empty()).then_some(Seen { ssid: ssid.into(), level: level.parse().ok()?, is_keyed })
    };
    let mut networks: Vec<Seen> = results.lines().filter_map(network).collect();
    networks.sort_by_key(|network| -network.level);
    let mut names: Vec<String> = Vec::new();
    networks.retain(|network| {
        !names.contains(&network.ssid) && {
            names.push(network.ssid.clone());
            true
        }
    });
    networks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_round_trip() {
        let home = Network { ssid: "Home Net".into(), passphrase: "correct horse".into() };
        let cafe = Network { ssid: "Cafe".into(), passphrase: String::new() };
        let text = secrets(&[home.clone(), cafe.clone()]);
        assert_eq!(text, "Home Net\tcorrect horse\nCafe\t\n", "a line a network");
        assert_eq!(networks(&text), [home.clone(), cafe.clone()], "the file reads back");
        let changed = Network { passphrase: "battery staple".into(), ..home.clone() };
        assert_eq!(
            with(networks(&text), changed.clone()),
            [cafe, changed],
            "a network added again takes its name's place"
        );
    }

    #[test]
    fn configuration_of_the_networks() {
        let networks = [
            Network { ssid: "Home".into(), passphrase: "say \"friend\"".into() },
            Network { ssid: "Cafe".into(), passphrase: String::new() },
        ];
        let expected = "ctrl_interface=/var/run/wpa_supplicant\n\
            network={\n\tssid=486f6d65\n\tscan_ssid=1\n\tpsk=\"say \"friend\"\"\n}\n\
            network={\n\tssid=43616665\n\tscan_ssid=1\n\tkey_mgmt=NONE\n}\n";
        assert_eq!(config(&networks), expected, "a keyed network with its passphrase, an open one without");
    }

    #[test]
    fn driver_ready_by_its_address() {
        assert!(is_ready("28:ef:01:23:45:67\n"), "an address of its own");
        assert!(!is_ready("00:00:00:00:00:00\n"), "the address before the chip has started");
        assert!(!is_ready(""), "no address");
    }

    #[test]
    fn events_of_the_control_socket() {
        assert_eq!(
            event("<3>CTRL-EVENT-CONNECTED - Connection to 00:11:22:33:44:55 completed [id=0 id_str=]"),
            Event::Connected
        );
        assert_eq!(event("<3>CTRL-EVENT-DISCONNECTED bssid=00:11:22:33:44:55 reason=3"), Event::Disconnected);
        assert_eq!(event("<3>CTRL-EVENT-SCAN-RESULTS "), Event::Scanned);
        let refused =
            "<3>CTRL-EVENT-SSID-TEMP-DISABLED id=0 ssid=\"Home\" auth_failures=1 duration=10 reason=WRONG_KEY";
        assert_eq!(event(refused), Event::WrongKey);
        assert_eq!(event("<3>CTRL-EVENT-BSS-ADDED 0 00:11:22:33:44:55"), Event::Other);
    }

    #[test]
    fn networks_a_scan_has_seen() {
        let results = "bssid / frequency / signal level / flags / ssid\n\
            00:11:22:33:44:55\t2437\t-71\t[WPA2-PSK-CCMP][ESS]\tHome\n\
            00:11:22:33:44:66\t2412\t-48\t[ESS]\tCafe\n\
            00:11:22:33:44:77\t2462\t-60\t[WPA2-PSK-CCMP][ESS]\tHome\n\
            00:11:22:33:44:88\t2462\t-80\t[ESS]\t\n";
        let expected = [
            Seen { ssid: "Cafe".into(), level: -48, is_keyed: false },
            Seen { ssid: "Home".into(), level: -60, is_keyed: true },
        ];
        assert_eq!(seen(results), expected, "the strongest first, a name once, no hidden network, no heading");
    }
}
