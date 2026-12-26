//! The person's own point for the prayer times (Settings › Prayer times ›
//! Exact location): coordinates as a map gives them, and when a location is
//! good enough to keep. The times are worked out at the point
//! ([`Site::at`](super::Site::at)); the name, clock, method and angles stay
//! the nearest listed place's.

use super::world::on_earth;

/// A location coarser than this (metres) doesn't become the exact point: the
/// city's own reference point is as good.
pub const EXACT_ACCURACY_M: f64 = 5_000.0;

/// Whether a location Windows says is good to `metres` may be kept (NaN and
/// infinity may not).
pub fn accurate_enough(metres: f64) -> bool {
    (0.0..=EXACT_ACCURACY_M).contains(&metres)
}

/// A point to 4 decimals (about 11 m), as settings keep it.
pub fn round_point((lat, lng): (f64, f64)) -> (f64, f64) {
    let round = |v: f64| (v * 1e4).round() / 1e4;
    (round(lat), round(lng))
}

/// Coordinates typed or pasted, as Google Maps gives them: "-6.914744,
/// 107.609810" (a comma, a space or both between, parentheses or not), or in
/// degrees, minutes and seconds, 6°54'53.1"S 107°36'35.3"E. Both decimal
/// numbers need their decimals, so "6,9" isn't taken for a point. `None` for
/// anything else: a city's name, one number, a point off the Earth.
pub fn parse_point(text: &str) -> Option<(f64, f64)> {
    let mut s = text.trim();
    if let Some(inner) = s.strip_prefix('(') {
        s = inner.strip_suffix(')')?.trim();
    }
    let (lat, lng) = decimal_pair(s).or_else(|| dms_pair(s))?;
    on_earth(lat, lng).then_some((lat, lng))
}

/// "-6.914744, 107.609810".
fn decimal_pair(s: &str) -> Option<(f64, f64)> {
    let (lat, lng) = s.split_once(',').or_else(|| s.split_once(char::is_whitespace))?;
    Some((decimal(lat.trim())?, decimal(lng.trim())?))
}

/// "-6.914744": a sign or none, digits, a point, digits.
fn decimal(s: &str) -> Option<f64> {
    let (whole, part) = s.strip_prefix(['-', '+']).unwrap_or(s).split_once('.')?;
    let digits = |d: &str| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit());
    if digits(whole) && digits(part) {
        s.parse().ok()
    } else {
        None
    }
}

/// 6°54'53.1"S 107°36'35.3"E (a comma between is fine too).
fn dms_pair(s: &str) -> Option<(f64, f64)> {
    let (lat, rest) = dms(s, ['N', 'S'])?;
    let rest = rest.trim_start();
    let (lng, rest) = dms(rest.strip_prefix(',').unwrap_or(rest), ['E', 'W'])?;
    rest.is_empty().then_some((lat, lng))
}

/// One of the two: degrees, minutes, seconds and the hemisphere's letter
/// (`halves`: the positive one, the negative one), and what follows it.
fn dms(s: &str, halves: [char; 2]) -> Option<(f64, &str)> {
    let (degrees, s) = number(s)?;
    let s = s.trim_start().strip_prefix('°')?;
    let (minutes, s) = number(s)?;
    // The plain marks, the primes and the curly quotes text editors make.
    let s = s.trim_start().strip_prefix(['\'', '′', '’'])?;
    let (seconds, s) = number(s)?;
    let s = s.trim_start().strip_prefix(['"', '″', '”'])?.trim_start();
    let mut rest = s.chars();
    let half = rest.next()?.to_ascii_uppercase();
    let sign = if half == halves[0] {
        1.0
    } else if half == halves[1] {
        -1.0
    } else {
        return None;
    };
    (minutes < 60.0 && seconds < 60.0).then(|| (sign * (degrees + minutes / 60.0 + seconds / 3600.0), rest.as_str()))
}

/// The number at the front (after any space), and what follows it.
fn number(s: &str) -> Option<(f64, &str)> {
    let s = s.trim_start();
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let (n, rest) = s.split_at(end);
    Some((n.parse().ok()?, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(got: Option<(f64, f64)>, lat: f64, lng: f64) -> bool {
        got.is_some_and(|(a, b)| (a - lat).abs() < 1e-5 && (b - lng).abs() < 1e-5)
    }

    #[test]
    fn coordinates_as_a_map_gives_them() {
        for s in [
            "-6.175400, 106.827200",
            "-6.175400,106.827200",
            "-6.175400 106.827200",
            "  (-6.175400, 106.827200)  ",
            "( -6.175400 , 106.827200 )",
            "-6.175400\u{a0}106.827200",
        ] {
            assert!(near(parse_point(s), -6.1754, 106.8272), "{s}");
        }
        assert!(near(parse_point("+51.500700, -0.124600"), 51.5007, -0.1246));
        for s in ["6°10'31.4\"S 106°49'37.9\"E", "6°10′31.4″S, 106°49′37.9″E", "6° 10' 31.4\" s 106° 49' 37.9\" e", "(6°10’31.4”S 106°49’37.9”E)"] {
            assert!(near(parse_point(s), -6.175389, 106.827194), "{s}");
        }
        assert!(near(parse_point("51°30'02.5\"N 0°07'28.6\"W"), 51.500694, -0.124611));
    }

    #[test]
    fn anything_else_is_left_to_the_city_search() {
        for s in [
            "",
            " ",
            "Bandung",
            "25 de Mayo",
            "-6.175400",
            "-6.175400,",
            ", 106.827200",
            "6,9",
            "-6,175400 106,827200",
            "-6 106",
            "-6.1754, 106.8272, 12.0",
            "-6.1754, 106.8272 Monas",
            "-6.1754, 106.8272)",
            "(-6.1754, 106.8272",
            "NaN, NaN",
            "inf, inf",
            "1.0e3, 2.0",
            "-.5, 1.0",
            "--6.1, 106.8",
            "91.0, 10.0",
            "10.0, 180.5",
            "999999999999999999999999999999.0, 1.0",
            "6°10'31.4\"S",
            "6°10'31.4\"E 106°49'37.9\"S",
            "6°70'31.4\"S 106°49'37.9\"E",
            "6°10'61.0\"S 106°49'37.9\"E",
            "96°10'31.4\"S 106°49'37.9\"E",
            "6°10'31.4\"S 106°49'37.9\"E x",
            "6°10'31.4\"",
            "°'\"",
            "Đà Nẵng, 1.0",
            "東京 35.0",
            "６.１, １０６.８",
        ] {
            assert_eq!(parse_point(s), None, "{s:?}");
        }
    }

    #[test]
    fn only_a_close_location_is_kept() {
        assert!(accurate_enough(0.0) && accurate_enough(30.0) && accurate_enough(EXACT_ACCURACY_M));
        for bad in [EXACT_ACCURACY_M + 1.0, 60_000.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!accurate_enough(bad), "{bad}");
        }
    }

    #[test]
    fn kept_to_four_decimals() {
        assert_eq!(round_point((-6.175403900000001, 106.82715349999999)), (-6.1754, 106.8272));
    }
}
