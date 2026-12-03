//! Astronomical calculations for the Sun & Moon card: lunar phase, solar zodiac sign,
//! upcoming lunar syzygies (including Supermoons), solstices/equinoxes, and meteor showers.

use crate::{sky, time};

const J2000_UNIX: f64 = 946_728_000.0; // 2000-01-01 12:00:00 UTC
const SYNODIC_MONTH: f64 = 29.530_588_853;
/// Ljubljana Koseze coordinates for local solar/twilight ephemeris.
const KOSEZE_LAT_DEG: f64 = 46.0715;
const KOSEZE_LON_DEG: f64 = 14.4765;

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

/// Daily solar geometry for Ljubljana Koseze: civil twilight, sunrise/sunset, golden
/// hours, solar noon, and current local progress through the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DaylightInfo {
    /// Civil dawn (sun crosses -6°), in Ljubljana minutes past midnight.
    pub civil_dawn_min: u32,
    /// Sunrise (ARSO official value when available, else -0.833° ephemeris).
    pub sunrise_min: u32,
    /// Solar noon in Ljubljana minutes past midnight.
    pub solar_noon_min: u32,
    /// Sunset (ARSO official value when available, else -0.833° ephemeris).
    pub sunset_min: u32,
    /// Civil dusk (sun crosses -6°), in Ljubljana minutes past midnight.
    pub civil_dusk_min: u32,
    /// End of morning golden hour (+6° elevation), when reached.
    pub morning_golden_end_min: Option<u32>,
    /// Start of evening golden hour (+6° elevation), when reached.
    pub evening_golden_start_min: Option<u32>,
    /// Current Ljubljana time in minutes past midnight (`0..1440`).
    pub now_min: u32,
}

impl DaylightInfo {
    /// Computes today's twilight, golden hour, and daylight progress for Ljubljana Koseze.
    /// Uses ARSO's official sunrise/sunset when available so displayed times always match.
    pub fn at(unix_utc: i64, arso_sun: Option<sky::SunTimes>) -> Self {
        let day = time::ljubljana_day(unix_utc);
        let (year, month, d) = time::civil_from_days(day);
        let noon_utc = time::ljubljana_to_unix(year, month, d, 12, 0, 0);
        let tz_offset_min = f64::from(time::ljubljana_offset_minutes(noon_utc));

        let days = (noon_utc as f64 - J2000_UNIX) / 86_400.0;
        let t = days / 36_525.0;

        let l0 = (280.466_46 + 36_000.769_83 * t).rem_euclid(360.0);
        let m = (357.529_11 + 35_999.050_29 * t).rem_euclid(360.0);
        let e = 0.016_708_634 - 0.000_042_037 * t;
        let c = (1.914_602 - 0.004_817 * t) * m.to_radians().sin()
            + 0.019_993 * (2.0 * m).to_radians().sin()
            + 0.000_289 * (3.0 * m).to_radians().sin();
        let lambda = (l0 + c).to_radians();
        let eps = (23.439_291 - 0.013_004 * t).to_radians();
        let dec = (eps.sin() * lambda.sin()).asin();

        let y = (eps * 0.5).tan().powi(2);
        let l0_rad = l0.to_radians();
        let m_rad = m.to_radians();
        let eot_rad = y * (2.0 * l0_rad).sin()
            - 2.0 * e * m_rad.sin()
            + 4.0 * e * y * m_rad.sin() * (2.0 * l0_rad).cos()
            - 0.5 * y * y * (4.0 * l0_rad).sin()
            - 1.25 * e * e * (2.0 * m_rad).sin();
        let eot_min = 4.0 * eot_rad.to_degrees();

        let noon_min = 720.0 - 4.0 * KOSEZE_LON_DEG - eot_min + tz_offset_min;
        let half_span = |alt_deg: f64| -> Option<f64> {
            let lat = KOSEZE_LAT_DEG.to_radians();
            let cos_h =
                (alt_deg.to_radians().sin() - lat.sin() * dec.sin()) / (lat.cos() * dec.cos());
            if !(-1.0..=1.0).contains(&cos_h) {
                return None;
            }
            Some(4.0 * cos_h.acos().to_degrees())
        };
        let clamp_min = |v: f64| v.round().clamp(0.0, 1439.0) as u32;

        let rise_half = half_span(-0.833).unwrap_or(360.0);
        let twilight_half = half_span(-6.0).unwrap_or(rise_half + 35.0);
        let golden_half = half_span(6.0);

        let (sunrise_min, sunset_min) = match arso_sun {
            Some(s) => (s.sunrise_min, s.sunset_min),
            None => (clamp_min(noon_min - rise_half), clamp_min(noon_min + rise_half)),
        };
        let civil_dawn_min = clamp_min(noon_min - twilight_half).min(sunrise_min);
        let civil_dusk_min = clamp_min(noon_min + twilight_half).max(sunset_min);
        let morning_golden_end_min =
            golden_half.map(|h| clamp_min(noon_min - h).max(sunrise_min));
        let evening_golden_start_min =
            golden_half.map(|h| clamp_min(noon_min + h).min(sunset_min));

        Self {
            civil_dawn_min,
            sunrise_min,
            solar_noon_min: clamp_min(noon_min),
            sunset_min,
            civil_dusk_min,
            morning_golden_end_min,
            evening_golden_start_min,
            now_min: time::ljubljana_minutes(unix_utc),
        }
    }

    pub fn sun_times(self) -> sky::SunTimes {
        sky::SunTimes {
            sunrise_min: self.sunrise_min,
            sunset_min: self.sunset_min,
        }
    }

    pub fn sunrise(self) -> String {
        self.sun_times().sunrise()
    }

    pub fn sunset(self) -> String {
        self.sun_times().sunset()
    }

    pub fn daylight_duration(self) -> String {
        self.sun_times().daylight()
    }

    pub fn is_daylight(self) -> bool {
        self.now_min >= self.sunrise_min && self.now_min < self.sunset_min
    }

    pub fn is_twilight(self) -> bool {
        (self.now_min >= self.civil_dawn_min && self.now_min < self.sunrise_min)
            || (self.now_min >= self.sunset_min && self.now_min < self.civil_dusk_min)
    }

    /// Short live phase and countdown, e.g. `"Daylight · 3 h 12 min left"` or `"Night · sunrise in 12 h 28 min"`.
    pub fn status_text(self) -> String {
        let now = self.now_min;
        if now < self.civil_dawn_min {
            format!("Night · sunrise in {}", format_span(self.sunrise_min - now))
        } else if now < self.sunrise_min {
            format!("Dawn · sunrise in {}", format_span(self.sunrise_min - now))
        } else if self
            .morning_golden_end_min
            .is_some_and(|end| now < end)
        {
            format!(
                "Golden hour · {} left",
                format_span(self.sunset_min - now)
            )
        } else if self
            .evening_golden_start_min
            .is_some_and(|start| now >= start && now < self.sunset_min)
        {
            format!(
                "Golden hour · sunset in {}",
                format_span(self.sunset_min - now)
            )
        } else if now < self.sunset_min {
            format!("Daylight · {} left", format_span(self.sunset_min - now))
        } else if now < self.civil_dusk_min {
            format!("Dusk · dark in {}", format_span(self.civil_dusk_min - now))
        } else {
            let until_rise = (1440 - now) + self.sunrise_min;
            format!("Night · sunrise in {}", format_span(until_rise))
        }
    }

    /// Compact twilight range label, e.g. `"Twilight 06:52–16:52"`.
    pub fn twilight_summary(self) -> String {
        format!(
            "Twilight {}–{}",
            format_clock(self.civil_dawn_min),
            format_clock(self.civil_dusk_min)
        )
    }

    /// Full multi-line hover breakdown of today's solar milestones.
    pub fn tooltip(self) -> String {
        let mut lines = vec![
            format!("Civil dawn: {}", format_clock(self.civil_dawn_min)),
            format!("Sunrise: {}", self.sunrise()),
        ];
        if let Some(end) = self.morning_golden_end_min {
            lines.push(format!(
                "Morning golden hour: {}–{}",
                self.sunrise(),
                format_clock(end)
            ));
        }
        lines.push(format!("Solar noon: {}", format_clock(self.solar_noon_min)));
        if let Some(start) = self.evening_golden_start_min {
            lines.push(format!(
                "Evening golden hour: {}–{}",
                format_clock(start),
                self.sunset()
            ));
        }
        lines.push(format!("Sunset: {}", self.sunset()));
        lines.push(format!("Civil dusk: {}", format_clock(self.civil_dusk_min)));
        lines.push(format!("Daylight: {}", self.daylight_duration()));
        lines.join("\n")
    }
}

fn format_clock(minutes: u32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

fn format_span(minutes: u32) -> String {
    let h = minutes / 60;
    let m = minutes % 60;
    if h == 0 {
        format!("{m} min")
    } else if m == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {m:02} min")
    }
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

    #[test]
    fn computes_ljubljana_twilight_and_golden_hours() {
        // 3 December 2026 17:56 UTC = 18:56 CET (winter night in Ljubljana).
        let dec3 = utc(2026, 12, 3, 17, 56);
        let winter = DaylightInfo::at(dec3, None);
        // Sunrise ~07:26 (446 min), sunset ~16:17 (977 min), civil dawn ~06:51, dusk ~16:52.
        assert!((443..=449).contains(&winter.sunrise_min), "{}", winter.sunrise());
        assert!((974..=981).contains(&winter.sunset_min), "{}", winter.sunset());
        assert!(winter.civil_dawn_min < winter.sunrise_min);
        assert!(winter.civil_dusk_min > winter.sunset_min);
        assert!(winter.morning_golden_end_min.unwrap() > winter.sunrise_min);
        assert!(winter.evening_golden_start_min.unwrap() < winter.sunset_min);
        assert!(!winter.is_daylight());
        assert!(winter.status_text().starts_with("Night · sunrise in "));

        // 21 June 2026 10:00 UTC = 12:00 CEST (summer solstice daylight in Ljubljana).
        let jun21 = utc(2026, 6, 21, 10, 0);
        let summer = DaylightInfo::at(jun21, None);
        // Summer sunrise ~05:11 (311 min), sunset ~20:56 (1256 min) -> ~15h45m daylight.
        assert!((307..=315).contains(&summer.sunrise_min), "{}", summer.sunrise());
        assert!((1252..=1261).contains(&summer.sunset_min), "{}", summer.sunset());
        assert!(summer.is_daylight());
        assert!(summer.status_text().starts_with("Daylight · "));
    }
}
