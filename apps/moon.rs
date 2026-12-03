//! Lunar phase calculation (Meeus simplified ecliptic elongation).

const J2000_UNIX: f64 = 946_728_000.0; // 2000-01-01 12:00:00 UTC
const SYNODIC_MONTH: f64 = 29.530_588_853;

#[derive(Debug, Clone, Copy)]
pub struct MoonPhase {
    /// Ecliptic elongation of the Moon from the Sun in degrees `[0, 360)`.
    /// `0` = new moon, `90` = first quarter, `180` = full moon, `270` = last quarter.
    pub angle_deg: f64,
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
        let illumination = 0.5 * (1.0 - angle_deg.to_radians().cos());
        let age_days = (angle_deg / 360.0) * SYNODIC_MONTH;

        Self {
            angle_deg,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time;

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
}
