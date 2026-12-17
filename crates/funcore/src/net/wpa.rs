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

/// Why a network is not kept whose passphrase no network of WPA can have.
pub const NO_PASSPHRASE: &str = "a passphrase has 8 to 63 characters";

impl Network {
    /// What the configuration says of its key; none where its passphrase is neither of the 8 to 63 characters WPA takes nor the key itself in 64 hexadecimal digits: one such network keeps `wpa_supplicant` from reading any.
    fn key(&self) -> Option<String> {
        match self.passphrase.len() {
            0 => Some("key_mgmt=NONE".into()),
            8..=63 => Some(format!("psk=\"{}\"", self.passphrase)),
            64 if self.passphrase.bytes().all(|digit| digit.is_ascii_hexdigit()) => {
                Some(format!("psk={}", self.passphrase))
            }
            _ => None,
        }
    }

    /// Whether a network may have its passphrase.
    pub fn can_be_joined(&self) -> bool {
        self.key().is_some()
    }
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
pub fn with(networks: Vec<Network>, added: Network) -> Vec<Network> {
    let mut networks = without(networks, &added.ssid);
    networks.push(added);
    networks
}

/// The networks but any of a name.
pub fn without(mut networks: Vec<Network>, ssid: &str) -> Vec<Network> {
    networks.retain(|network| network.ssid != ssid);
    networks
}

/// The configuration `wpa_supplicant` joins any of the networks with that can be joined; each name is written as hexadecimal, which takes every byte.
pub fn config(networks: &[Network]) -> String {
    let mut text = format!("ctrl_interface={CONTROL}\n");
    for (network, key) in networks.iter().filter_map(|network| Some((network, network.key()?))) {
        let ssid: String = network.ssid.bytes().map(|byte| format!("{byte:02x}")).collect();
        text += &format!("network={{\n\tssid={ssid}\n\tscan_ssid=1\n\t{key}\n}}\n");
    }
    text
}

/// Whether a message of the supplicant, like `<3>CTRL-EVENT-CONNECTED - Connection to ... completed`, says that a network took the Kindle in.
pub fn is_joined(message: &str) -> bool {
    message.split_once('>').is_some_and(|(_, event)| event.starts_with("CTRL-EVENT-CONNECTED"))
}

/// Whether a message answers a request: an event begins with its level between `<` and `>`.
pub fn is_reply(message: &str) -> bool {
    !message.starts_with('<')
}

/// A network a scan has seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub ssid: String,
    /// The signal's level in dBm.
    pub level: i32,
    pub is_keyed: bool,
}

/// A network's name from how the supplicant prints it, which is with escapes for all but plain ASCII; one that is no text, or holds what would end its line or field of the secrets file, stays as it is printed.
fn named(printed: &str) -> String {
    let mut name = Vec::new();
    let mut rest = printed.as_bytes();
    while let [first, after @ ..] = rest {
        let (byte, next) = match (first, after) {
            (b'\\', [b'x', digits @ ..]) if let Some(byte) = hexadecimal(digits) => (byte, &digits[2..]),
            (b'\\', [escape @ (b'\\' | b'"'), next @ ..]) => (*escape, next),
            (b'\\', _) => return printed.into(),
            _ => (*first, after),
        };
        name.push(byte);
        rest = next;
    }
    String::from_utf8(name).ok().filter(|name| !name.contains(char::is_control)).unwrap_or_else(|| printed.into())
}

/// The byte that two digits begin with.
fn hexadecimal(digits: &[u8]) -> Option<u8> {
    u8::from_str_radix(core::str::from_utf8(digits.get(..2)?).ok()?, 16).ok()
}

/// The networks of a scan's results, the strongest first, each name once: lines of address, frequency, level, flags and name.
pub fn seen(results: &str) -> Vec<Seen> {
    let network = |line: &str| {
        let mut fields = line.split(FIELD);
        let (_, _, level, flags, ssid) =
            (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let is_keyed = KEYED.iter().any(|flag| flags.contains(flag));
        (!ssid.is_empty()).then_some(Seen { ssid: named(ssid), level: level.parse().ok()?, is_keyed })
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
        assert_eq!(without(networks(&text), "Cafe"), [home], "and one that is forgotten leaves the others");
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
        let key = |passphrase: &str| Network { ssid: "Home".into(), passphrase: passphrase.into() }.key();
        assert_eq!([key("1234567"), key(&"a".repeat(64).replace("aa", "ag"))], [None, None], "no passphrase of WPA");
        assert_eq!(key(&"0a".repeat(32)), Some(format!("psk={}", "0a".repeat(32))), "a key itself is no passphrase");
        let mistyped = Network { ssid: "Cafe".into(), passphrase: "short".into() };
        let others = [&networks[..1], &[mistyped], &networks[1..]].concat();
        assert_eq!(config(&others), expected, "one that cannot be joined does not stand in the others' way");
    }

    #[test]
    fn driver_ready_by_its_address() {
        assert!(is_ready("28:ef:01:23:45:67\n"), "an address of its own");
        assert!(!is_ready("00:00:00:00:00:00\n"), "the address before the chip has started");
        assert!(!is_ready(""), "no address");
    }

    #[test]
    fn messages_of_the_control_socket() {
        let connected = "<3>CTRL-EVENT-CONNECTED - Connection to 00:11:22:33:44:55 completed [id=0 id_str=]";
        assert!(is_joined(connected));
        assert!(!is_joined("<3>CTRL-EVENT-DISCONNECTED bssid=00:11:22:33:44:55 reason=3"));
        assert!(!is_reply(connected), "an event answers nothing");
        assert!(is_reply("bssid / frequency / signal level / flags / ssid\n"), "a scan's results answer their request");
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
        let name_of = |printed: &str| seen(&format!("00:11:22:33:44:55\t2437\t-71\t[ESS]\t{printed}\n")).remove(0).ssid;
        assert_eq!(name_of(r#"Caf\xc3\xa9 \\ \"o\" \x22"#), "Caf\u{E9} \\ \"o\" \"", "its bytes");
        for printed in [r"\xe9", r"a \q", r"a \x", r"Cafe\nHome\tmine", r"Cafe\x0aHome\x09mine"] {
            assert_eq!(name_of(printed), printed, "or as it is printed where they are no text of one field");
        }
    }
}
