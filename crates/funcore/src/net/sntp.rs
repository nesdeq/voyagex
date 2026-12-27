use crate::codec::bytes::be32;

/// The servers the time is asked of, and the port they answer on.
pub const SERVER: &str = "pool.ntp.org";
pub const PORT: u16 = 123;
pub const PACKET: usize = 48;

/// No warning of a leap second, version 4, a client's request (RFC 4330).
const REQUEST: u8 = 0x23;
const MODE: u8 = 0x07;
const SERVER_MODE: u8 = 4;
/// A server without a time of its own answers with stratum 0.
const NO_STRATUM: u8 = 0;
const STRATUM: usize = 1;
const ORIGINATE: usize = 24;
const TRANSMIT: usize = 40;
/// The seconds from 1900, where the protocol's clock begins, to 1970.
const TO_1970: u64 = 2_208_988_800;
/// The seconds its 32 bits count: from 2036 on they begin anew, which is told by their first bit (RFC 4330, 3).
const ERA: u64 = 1 << 32;
const MICROS: u64 = 1_000_000;

/// The request sent at a moment of the clock as it is, in seconds since 1970 and microseconds.
pub fn request(seconds: i64, micros: u32) -> [u8; PACKET] {
    let mut packet = [0; PACKET];
    packet[0] = REQUEST;
    let since_1900 = (seconds as u64).wrapping_add(TO_1970) as u32;
    let fraction = ((u64::from(micros) << 32) / MICROS) as u32;
    packet[TRANSMIT..TRANSMIT + 4].copy_from_slice(&since_1900.to_be_bytes());
    packet[TRANSMIT + 4..].copy_from_slice(&fraction.to_be_bytes());
    packet
}

/// The time a server's answer to the request tells, in seconds since 1970 and microseconds.
pub fn parse(answer: &[u8], request: &[u8; PACKET]) -> Option<(i64, u32)> {
    let is_answer = answer.len() >= PACKET
        && answer[0] & MODE == SERVER_MODE
        && answer[STRATUM] != NO_STRATUM
        && answer[ORIGINATE..ORIGINATE + 8] == request[TRANSMIT..];
    let (seconds, fraction) = (be32(answer, TRANSMIT)?, be32(answer, TRANSMIT + 4)?);
    let since_1900 = u64::from(seconds) + if seconds.leading_zeros() > 0 { ERA } else { 0 };
    let micros = (u64::from(fraction) * MICROS) >> 32;
    is_answer.then(|| (since_1900.saturating_sub(TO_1970) as i64, micros as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-15 16:41:01 UTC.
    const MOMENT: i64 = 1_797_352_861;

    fn answer(request: &[u8; PACKET], stratum: u8) -> [u8; PACKET] {
        let mut answer = [0; PACKET];
        (answer[0], answer[STRATUM]) = (0x24, stratum);
        answer[ORIGINATE..ORIGINATE + 8].copy_from_slice(&request[TRANSMIT..]);
        let server = (MOMENT as u64 + 5 + TO_1970) as u32;
        answer[TRANSMIT..TRANSMIT + 4].copy_from_slice(&server.to_be_bytes());
        answer[TRANSMIT + 4..].copy_from_slice(&0x8000_0000u32.to_be_bytes());
        answer
    }

    #[test]
    fn request_carries_its_time() {
        let packet = request(MOMENT, 500_000);
        assert_eq!(packet[0], 0x23, "version 4, a client");
        assert_eq!(be32(&packet, TRANSMIT), Some((MOMENT as u64 + TO_1970) as u32), "seconds since 1900");
        assert_eq!(be32(&packet, TRANSMIT + 4), Some(0x8000_0000), "half a second as a binary fraction");
        assert!(packet[1..TRANSMIT].iter().all(|byte| *byte == 0), "nothing else is set");
    }

    #[test]
    fn answer_tells_the_servers_time() {
        let packet = request(MOMENT, 0);
        assert_eq!(
            parse(&answer(&packet, 2), &packet),
            Some((MOMENT + 5, 500_000)),
            "the server's clock, five and a half seconds on"
        );
        assert_eq!(parse(&answer(&packet, 0), &packet), None, "a server without a time of its own");
        assert_eq!(parse(&answer(&request(MOMENT, 1), 2), &packet), None, "an answer to another request");
        assert_eq!(parse(&answer(&packet, 2)[..40], &packet), None, "an answer cut short");
        let mut other = answer(&packet, 2);
        other[0] = 0x23;
        assert_eq!(parse(&other, &packet), None, "a packet that is no server's answer");
    }

    #[test]
    fn clock_goes_on_in_2036() {
        // 2036-02-07 06:28:16 UTC, when the seconds since 1900 no longer fit their 32 bits.
        const TURN: i64 = 2_085_978_496;
        for moment in [TURN - 1, TURN, TURN + 1] {
            let packet = request(moment, 0);
            let mut answer = answer(&packet, 2);
            answer.copy_within(ORIGINATE..ORIGINATE + 8, TRANSMIT);
            assert_eq!(parse(&answer, &packet), Some((moment, 0)));
        }
    }
}
