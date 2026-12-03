//! Astronomical calculations for the Sun & Moon card: lunar phase, solar zodiac sign,
//! upcoming lunar syzygies (including Supermoons), solstices/equinoxes, and meteor showers.

use crate::time;

const J2000_UNIX: f64 = 946_728_000.0; // 2000-01-01 12:00:00 UTC
const SYNODIC_MONTH: f64 = 29.530_588_853;

#[derive(Debug, Clone, Copy)]
pub struct MoonPhase {
    /// Ecliptic elongation of the Moon from the Sun in degrees `[0, 360)`.
    /// `0` = new moon, `90` = first quarter, `180` = full moon, `270` = last quarter.
    pub angle_deg: f64,
    /// Moon's mean anomaly in degrees `[0, 360)`. Near `0` / `360` is lunar perigee.
    pub mean_anomaly_deg: f64,
    /// Illuminated fraction in `0.0..=1.0`.
    pub illumination: f64,
    /// Approximate lunar age in days since new moon (`0.0..29.53`).
    pub age_days: f64,
}

impl MoonPhase {
    /// Computes the moon phase at the given Unix timestamp (seconds since 1970-01-01 UTC).
    pub fn at(unix_utc: i64) -> Self {
        let days = (unix_utc as f64 - J2000_UNIX) / 86_400.0;
        let t = days / 36_525.0;

        let d = 297.850_192_1 + 445_267.111_403_4 * t;
        let m = 357.529_109_2 + 35_999.050_290_9 * t;
        let mp = 134.963_396_4 + 477_198.867_505_5 * t;

        let psi = d
            + 6.288_774 * mp.to_radians().sin()
            + 1.274_027 * (2.0 * d - mp).to_radians().sin()
            + 0.658_314 * (2.0 * d).to_radians().sin()
            + 0.213_618 * (2.0 * mp).to_radians().sin()
            - 2.099_718 * m.to_radians().sin()
            - 0.019_993 * (2.0 * m).to_radians().sin();

        let angle_deg = psi.rem_euclid(360.0);
        let mean_anomaly_deg = mp.rem_euclid(360.0);
        let illumination = 0.5 * (1.0 - angle_deg.to_radians().cos());
        let age_days = (angle_deg / 360.0) * SYNODIC_MONTH;

        Self {
            angle_deg,
            mean_anomaly_deg,
            illumination,
            age_days,
        }
    }

    /// Plain-English phase name.
    pub fn name(self) -> &'static str {
        match self.angle_deg {
            a if !(7.0..353.0).contains(&a) => "New moon",
            a if a < 83.0 => "Waxing crescent",
            a if a < 97.0 => "First quarter",
            a if a < 173.0 => "Waxing gibbous",
            a if a < 187.0 => "Full moon",
            a if a < 263.0 => "Waning gibbous",
            a if a < 277.0 => "Last quarter",
            _ => "Waning crescent",
        }
    }

    /// Rounded illumination percentage (`0..=100`).
    pub fn percent(self) -> u8 {
        (self.illumination * 100.0).round().clamp(0.0, 100.0) as u8
    }

    /// Whether the Moon is close enough to perigee to qualify as a supermoon at full phase.
    pub fn near_perigee(self) -> bool {
        self.mean_anomaly_deg <= 25.0 || self.mean_anomaly_deg >= 335.0
    }
}

/// Apparent solar ecliptic longitude in degrees `[0, 360)`.
/// `0°` = Spring equinox (Aries), `90°` = Summer solstice (Cancer),
/// `180°` = Autumn equinox (Libra), `270°` = Winter solstice (Capricorn).
pub fn solar_longitude_deg(unix_utc: i64) -> f64 {
    let days = (unix_utc as f64 - J2000_UNIX) / 86_400.0;
    let t = days / 36_525.0;
    let l0 = 280.466_46 + 36_000.769_83 * t;
    let m = 357.529_11 + 35_999.050_29 * t;
    let c = (1.914_602 - 0.004_817 * t) * m.to_radians().sin()
        + 0.019_993 * (2.0 * m).to_radians().sin()
        + 0.000_289 * (3.0 * m).to_radians().sin();
    (l0 + c).rem_euclid(360.0)
}

/// Current tropical zodiac sun sign `(symbol, name)` from solar ecliptic longitude.
pub fn zodiac_sign(unix_utc: i64) -> (&'static str, &'static str) {
    const SIGNS: [(&str, &str); 12] = [
        ("♈", "Aries"),
        ("♉", "Taurus"),
        ("♊", "Gemini"),
        ("♋", "Cancer"),
        ("♌", "Leo"),
        ("♍", "Virgo"),
        ("♎", "Libra"),
        ("♏", "Scorpio"),
        ("♐", "Sagittarius"),
        ("♑", "Capricorn"),
        ("♒", "Aquarius"),
        ("♓", "Pisces"),
    ];
    let index = (solar_longitude_deg(unix_utc) / 30.0).floor() as usize % 12;
    SIGNS[index]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkyEvent {
    pub icon: &'static str,
    pub title: String,
    /// Compact timing label, e.g. "Today", "in 6 days", "peaks Dec 14".
    pub when: String,
    /// Full context shown on hover.
    pub detail: String,
    /// Days from today (`0` = today / active now), used for chronological ordering.
    pub days_away: i64,
}

/// Returns upcoming celestial events around `unix_utc` (lunar phases, solstices/equinoxes,
/// and major meteor showers), sorted soonest-first.
pub fn upcoming_events(unix_utc: i64) -> Vec<SkyEvent> {
    let today = time::ljubljana_day(unix_utc);
    let mut events = Vec::new();

    // 1. Next New Moon and Full Moon within the next 30 days.
    let mut found_new = false;
    let mut found_full = false;
    let mut prev_angle = MoonPhase::at(ljubljana_day_end(today - 1)).angle_deg;
    for offset in 0..=30 {
        let day = today + offset;
        let phase = MoonPhase::at(ljubljana_day_end(day));
        if !found_new && crossed(prev_angle, phase.angle_deg, 0.0) {
            found_new = true;
            let date = short_date(day);
            events.push(SkyEvent {
                icon: "🌑",
                title: "New Moon".to_owned(),
                when: relative_days(offset),
                detail: format!("New Moon on {date} — darkest skies for stargazing"),
                days_away: offset,
            });
        }
        if !found_full && crossed(prev_angle, phase.angle_deg, 180.0) {
            found_full = true;
            let (_, month, _) = time::civil_from_days(day);
            let date = short_date(day);
            let base = full_moon_name(month);
            let (title, detail) = if phase.near_perigee() {
                (
                    format!("{base} Supermoon"),
                    format!("{base} Full Supermoon on {date} — Moon near closest point to Earth"),
                )
            } else {
                (
                    format!("{base} Full Moon"),
                    format!("{base} Full Moon on {date}"),
                )
            };
            events.push(SkyEvent {
                icon: "🌕",
                title,
                when: relative_days(offset),
                detail,
                days_away: offset,
            });
        }
        prev_angle = phase.angle_deg;
        if found_new && found_full {
            break;
        }
    }

    // 2. Solstices and equinoxes within the next 30 days.
    let mut prev_sun = solar_longitude_deg(ljubljana_day_end(today - 1));
    for offset in 0..=30 {
        let day = today + offset;
        let lon = solar_longitude_deg(ljubljana_day_end(day));
        let seasons = [
            (0.0, "🌱", "Spring Equinox", "Equal day and night · Sun enters Aries"),
            (90.0, "☀", "Summer Solstice", "Longest day of the year · Sun enters Cancer"),
            (180.0, "🍂", "Autumn Equinox", "Equal day and night · Sun enters Libra"),
            (270.0, "❄", "Winter Solstice", "Shortest day of the year · Sun enters Capricorn"),
        ];
        for (target, icon, name, note) in seasons {
            if crossed(prev_sun, lon, target) {
                let date = short_date(day);
                events.push(SkyEvent {
                    icon,
                    title: name.to_owned(),
                    when: relative_days(offset),
                    detail: format!("{name} on {date} — {note}"),
                    days_away: offset,
                });
            }
        }
        prev_sun = lon;
    }

    // 3. Major annual meteor showers active now or peaking within 16 days.
    let (year, _, _) = time::civil_from_days(today);
    for shower in METEOR_SHOWERS {
        for y in [year, year + 1] {
            let start = time::days_from_civil(y, shower.start_month, shower.start_day);
            let peak = time::days_from_civil(y, shower.peak_month, shower.peak_day);
            let end = time::days_from_civil(y, shower.end_month, shower.end_day);
            if today > end {
                continue;
            }
            let days_to_peak = peak - today;
            let active = today >= start && today <= end;
            if active || (0..=16).contains(&days_to_peak) {
                let when = if days_to_peak == 0 {
                    "Peak tonight!".to_owned()
                } else if days_to_peak == 1 {
                    "peaks tomorrow".to_owned()
                } else if days_to_peak > 1 {
                    format!("peaks {}", short_date(peak))
                } else {
                    format!("active till {}", short_date(end))
                };
                events.push(SkyEvent {
                    icon: "☄",
                    title: format!("{} meteors", shower.name),
                    when,
                    detail: format!(
                        "{} meteor shower: active {} – {}, peak {} (up to {} meteors/h)",
                        shower.name,
                        short_date(start),
                        short_date(end),
                        short_date(peak),
                        shower.zhr
                    ),
                    days_away: days_to_peak.max(0),
                });
                break;
            }
        }
    }

    events.sort_by_key(|e| e.days_away);
    events
}

struct MeteorShower {
    name: &'static str,
    start_month: i64,
    start_day: i64,
    peak_month: i64,
    peak_day: i64,
    end_month: i64,
    end_day: i64,
    zhr: u16,
}

const METEOR_SHOWERS: [MeteorShower; 9] = [
    MeteorShower { name: "Quadrantids", start_month: 1, start_day: 1, peak_month: 1, peak_day: 4, end_month: 1, end_day: 5, zhr: 80 },
    MeteorShower { name: "Lyrids", start_month: 4, start_day: 16, peak_month: 4, peak_day: 22, end_month: 4, end_day: 25, zhr: 18 },
    MeteorShower { name: "Eta Aquariids", start_month: 4, start_day: 19, peak_month: 5, peak_day: 6, end_month: 5, end_day: 28, zhr: 50 },
    MeteorShower { name: "Delta Aquariids", start_month: 7, start_day: 12, peak_month: 7, peak_day: 30, end_month: 8, end_day: 23, zhr: 25 },
    MeteorShower { name: "Perseids", start_month: 7, start_day: 17, peak_month: 8, peak_day: 13, end_month: 8, end_day: 24, zhr: 100 },
    MeteorShower { name: "Orionids", start_month: 10, start_day: 2, peak_month: 10, peak_day: 21, end_month: 11, end_day: 7, zhr: 20 },
    MeteorShower { name: "Leonids", start_month: 11, start_day: 6, peak_month: 11, peak_day: 17, end_month: 11, end_day: 30, zhr: 15 },
    MeteorShower { name: "Geminids", start_month: 12, start_day: 4, peak_month: 12, peak_day: 14, end_month: 12, end_day: 17, zhr: 120 },
    MeteorShower { name: "Ursids", start_month: 12, start_day: 17, peak_month: 12, peak_day: 22, end_month: 12, end_day: 26, zhr: 10 },
];

fn full_moon_name(month: i64) -> &'static str {
    match month {
        1 => "Wolf",
        2 => "Snow",
        3 => "Worm",
        4 => "Pink",
        5 => "Flower",
        6 => "Strawberry",
        7 => "Buck",
        8 => "Sturgeon",
        9 => "Harvest",
        10 => "Hunter's",
        11 => "Beaver",
        _ => "Cold",
    }
}

fn short_date(day: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, month, d) = time::civil_from_days(day);
    let m = MONTHS[(month - 1).clamp(0, 11) as usize];
    format!("{m} {d}")
}

fn relative_days(offset: i64) -> String {
    match offset {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        n => format!("in {n} days"),
    }
}

/// End of a Ljubljana local day (23:59:59 local time) so crossings occurring anytime
/// on that calendar day are attributed to that exact day.
fn ljubljana_day_end(day: i64) -> i64 {
    let (year, month, d) = time::civil_from_days(day);
    time::ljubljana_to_unix(year, month, d, 23, 59, 59)
}

/// True if an angle advancing forward modulo 360 crossed `target` between `prev` and `curr`.
fn crossed(prev: f64, curr: f64, target: f64) -> bool {
    let a = (prev - target).rem_euclid(360.0);
    let b = (curr - target).rem_euclid(360.0);
    // Crossing 0° means wrapping from > 300° to < 60° (forward step is <= 15°/day).
    a > 300.0 && b < 60.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
        time::days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60
    }

    #[test]
    fn matches_known_lunar_phases() {
        // 2024-04-08 18:21 UTC total solar eclipse (new moon).
        let new = MoonPhase::at(utc(2024, 4, 8, 18, 21));
        assert_eq!(new.name(), "New moon");
        assert_eq!(new.percent(), 0);

        // 2024-04-15 19:13 UTC first quarter.
        let first = MoonPhase::at(utc(2024, 4, 15, 19, 13));
        assert_eq!(first.name(), "First quarter");
        assert!((49..=51).contains(&first.percent()));

        // 2024-04-23 23:49 UTC full moon.
        let full = MoonPhase::at(utc(2024, 4, 23, 23, 49));
        assert_eq!(full.name(), "Full moon");
        assert_eq!(full.percent(), 100);

        // 2024-05-01 11:27 UTC last quarter.
        let last = MoonPhase::at(utc(2024, 5, 1, 11, 27));
        assert_eq!(last.name(), "Last quarter");
        assert!((49..=51).contains(&last.percent()));
    }

    #[test]
    fn computes_zodiac_and_december_2026_events() {
        let dec3 = utc(2026, 12, 3, 17, 0);
        assert_eq!(zodiac_sign(dec3), ("♐", "Sagittarius"));
        assert_eq!(zodiac_sign(utc(2026, 12, 22, 12, 0)), ("♑", "Capricorn"));
        assert_eq!(zodiac_sign(utc(2026, 3, 21, 12, 0)), ("♈", "Aries"));

        let events = upcoming_events(dec3);
        let titles: Vec<&str> = events.iter().map(|e| e.title.as_str()).collect();
        assert!(titles.contains(&"New Moon"), "events: {titles:?}");
        assert!(titles.contains(&"Geminids meteors"), "events: {titles:?}");
        assert!(titles.contains(&"Winter Solstice"), "events: {titles:?}");
        assert!(titles.contains(&"Cold Supermoon"), "events: {titles:?}");
        let solstice = events.iter().find(|e| e.title == "Winter Solstice").unwrap();
        assert_eq!(solstice.days_away, 18);
        assert!(solstice.detail.contains("Dec 21"), "{}", solstice.detail);
    }
}
