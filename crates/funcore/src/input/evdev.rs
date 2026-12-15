use core::fmt;

/// One record of an input device, as a 32-bit kernel writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub seconds: u32,
    pub micros: u32,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

impl Event {
    pub const SIZE: usize = 16;

    pub fn read(record: &[u8; Self::SIZE]) -> Self {
        let [s0, s1, s2, s3, m0, m1, m2, m3, k0, k1, c0, c1, v0, v1, v2, v3] = *record;
        Self {
            seconds: u32::from_le_bytes([s0, s1, s2, s3]),
            micros: u32::from_le_bytes([m0, m1, m2, m3]),
            kind: u16::from_le_bytes([k0, k1]),
            code: u16::from_le_bytes([c0, c1]),
            value: i32::from_le_bytes([v0, v1, v2, v3]),
        }
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { seconds, micros, kind, code, value } = self;
        write!(f, "{seconds}.{micros:06} type {kind} code {code} value {value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POWER_PRESS: [u8; Event::SIZE] = [0x10, 0x27, 0, 0, 0x40, 0xE2, 0x01, 0, 1, 0, 116, 0, 1, 0, 0, 0];

    #[test]
    fn record_fields() {
        let event = Event::read(&POWER_PRESS);
        assert_eq!(
            event,
            Event { seconds: 10000, micros: 123456, kind: 1, code: 116, value: 1 },
            "each field is read little-endian at its offset"
        );
        assert_eq!(event.to_string(), "10000.123456 type 1 code 116 value 1", "the log line names every field");
    }
}
