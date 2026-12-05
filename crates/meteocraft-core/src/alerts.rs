//! Weather alerts: frost, wind, rain, rain approaching on the radar, fast-falling
//! pressure, and poor air quality. Each alert fires when its condition begins and not
//! again until the condition has clearly ended, so a reading hovering around a threshold
//! stays quiet.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::air_quality;
use crate::station::StationData;
use crate::{beaufort, direction_name, number, value_of};

const FROST: f32 = 0.0;
const FROST_CLEARED: f32 = 1.0;
/// The start of a fresh breeze (Beaufort 5).
const WIND: f32 = 29.0;
const WIND_CLEARED: f32 = 20.0;
/// A fall of 3 hPa in 3 hours is what forecasters call falling quickly.
const PRESSURE_FALL: f32 = 3.0;
const PRESSURE_FALL_CLEARED: f32 = 1.5;
const PRESSURE_PERIOD: Duration = Duration::from_secs(3 * 3600);
/// Close enough on the radar to be worth a warning, and far enough again to clear it.
const NEARBY_KM: f32 = 40.0;
const NEARBY_CLEARED_KM: f32 = 55.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Frost,
    Wind,
    Rain,
    Pressure,
    Nearby,
    AirQuality,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Frost,
        Kind::Wind,
        Kind::Rain,
        Kind::Pressure,
        Kind::Nearby,
        Kind::AirQuality,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Frost => "Frost",
            Kind::Wind => "Wind",
            Kind::Rain => "Rain",
            Kind::Pressure => "Falling pressure",
            Kind::Nearby => "Rain nearby",
            Kind::AirQuality => "Poor air quality",
        }
    }

    pub fn rule(self) -> String {
        match self {
            Kind::Frost => format!("The temperature drops to {FROST:.0} °C or below"),
            Kind::Wind => format!("The wind reaches {WIND:.0} km/h, a fresh breeze"),
            Kind::Rain => "Rain starts to fall".to_owned(),
            Kind::Pressure => format!(
                "The pressure falls {PRESSURE_FALL:.0} hPa or more within {} hours",
                PRESSURE_PERIOD.as_secs() / 3600
            ),
            Kind::Nearby => format!(
                "Rain or snow on the radar comes within {NEARBY_KM:.0} km and is getting closer"
            ),
            Kind::AirQuality => {
                "Ljubljana air quality reaches Poor or worse (European AQI)".to_owned()
            }
        }
    }

    /// The name in the saved settings.
    fn key(self) -> &'static str {
        match self {
            Kind::Frost => "frost",
            Kind::Wind => "wind",
            Kind::Rain => "rain",
            Kind::Pressure => "pressure",
            Kind::Nearby => "nearby",
            Kind::AirQuality => "air_quality",
        }
    }

    /// Newer alerts default to on when upgrading from older saved settings that lack their key.
    fn default_on_when_missing(self) -> bool {
        matches!(self, Kind::Nearby | Kind::AirQuality)
    }
}

/// Rain on the radar, relative to Koseze.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Nearby {
    pub km: f32,
    pub from: &'static str,
    pub closer: bool,
    pub overhead: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub kind: Kind,
    pub title: String,
    pub body: String,
}

/// The measurements the alerts look at.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conditions {
    pub temperature: Option<f32>,
    pub wind_kmh: Option<f32>,
    /// Where the wind blows from, e.g. "northwest".
    pub wind_from: String,
    pub rain_last_hour: Option<f32>,
    pub pressure: Option<f32>,
}

impl Conditions {
    pub fn of(data: &StationData) -> Self {
        let point = data.wind.direction.split_whitespace().next().unwrap_or("");
        Self {
            temperature: number(value_of(data.reading("temperatura"))),
            wind_kmh: data.wind.speed_kmh,
            wind_from: direction_name(point).to_owned(),
            rain_last_hour: number(value_of(data.precipitation("padavine v zadnji uri"))),
            pressure: number(value_of(data.reading("zračni tlak"))),
        }
    }
}

pub struct Watch {
    enabled: [bool; Kind::ALL.len()],
    /// Whether each condition held at the last measurement; `None` before the first,
    /// which only sets the baseline: conditions that already hold at startup are not news.
    active: Option<[bool; Kind::ALL.len()]>,
    /// Whether rain on the radar was approaching last time; `None` before the first look.
    radar_active: Option<bool>,
    /// Highest bad air-quality index alerted so far (`Some(None)` when currently clear,
    /// `None` before the first air-quality observation).
    air_quality_active: Option<Option<air_quality::Index>>,
    pressure: VecDeque<(Instant, f32)>,
}

impl Watch {
    /// `settings` is what `settings()` returned last time; without it every alert is on.
    pub fn new(settings: Option<&str>) -> Self {
        let enabled = match settings {
            None => [true; Kind::ALL.len()],
            Some("") => [false; Kind::ALL.len()],
            Some(settings) => Kind::ALL.map(|kind| {
                if kind.default_on_when_missing() {
                    let disabled_key = format!("!{}", kind.key());
                    !settings.split(',').any(|key| key.trim() == disabled_key)
                } else {
                    settings.split(',').any(|key| key.trim() == kind.key())
                }
            }),
        };
        Self {
            enabled,
            active: None,
            radar_active: None,
            air_quality_active: None,
            pressure: VecDeque::new(),
        }
    }

    pub fn settings(&self) -> String {
        let mut keys: Vec<String> = Kind::ALL
            .into_iter()
            .filter(|&kind| self.is_enabled(kind))
            .map(|kind| kind.key().to_owned())
            .collect();
        // Older saves lack keys added later; missing means on, so record the off state.
        for kind in Kind::ALL {
            if kind.default_on_when_missing() && !self.is_enabled(kind) {
                keys.push(format!("!{}", kind.key()));
            }
        }
        keys.join(",")
    }

    pub fn is_enabled(&self, kind: Kind) -> bool {
        self.enabled[kind as usize]
    }

    pub fn set_enabled(&mut self, kind: Kind, enabled: bool) {
        self.enabled[kind as usize] = enabled;
    }

    /// The alerts that the measurement `now` starts.
    pub fn check(&mut self, now: Instant, conditions: &Conditions) -> Vec<Alert> {
        if let Some(pressure) = conditions.pressure {
            self.pressure.push_back((now, pressure));
        }
        while self
            .pressure
            .front()
            .is_some_and(|&(at, _)| now.duration_since(at) > PRESSURE_PERIOD)
        {
            self.pressure.pop_front();
        }
        let fall = conditions.pressure.map(|pressure| {
            self.pressure
                .iter()
                .map(|&(_, p)| p)
                .fold(pressure, f32::max)
                - pressure
        });

        let before = self.active;
        let active = Kind::ALL.map(|kind| {
            let was = before.is_some_and(|active| active[kind as usize]);
            let rising = |value: Option<f32>, on: f32, off: f32| {
                value.map_or(was, |v| if was { v >= off } else { v >= on })
            };
            match kind {
                Kind::Frost => conditions
                    .temperature
                    .map_or(was, |t| if was { t < FROST_CLEARED } else { t <= FROST }),
                Kind::Wind => rising(conditions.wind_kmh, WIND, WIND_CLEARED),
                Kind::Rain => conditions.rain_last_hour.map_or(was, |mm| mm > 0.0),
                Kind::Pressure => rising(fall, PRESSURE_FALL, PRESSURE_FALL_CLEARED),
                Kind::Nearby | Kind::AirQuality => was,
            }
        });
        self.active = Some(active);

        let Some(before) = before else {
            return Vec::new();
        };
        Kind::ALL
            .into_iter()
            .filter(|&kind| {
                active[kind as usize] && !before[kind as usize] && self.is_enabled(kind)
            })
            .filter_map(|kind| alert(kind, conditions, fall))
            .collect()
    }

    /// The alert that starts when rain on the radar comes closer to Koseze.
    pub fn check_radar(&mut self, nearby: Option<Nearby>) -> Option<Alert> {
        let approaching = nearby.is_some_and(|n| !n.overhead && n.km < NEARBY_KM && n.closer);
        let hold = nearby.is_some_and(|n| !n.overhead && n.km < NEARBY_CLEARED_KM);
        let active = match self.radar_active {
            Some(true) => hold,
            _ => approaching,
        };
        let before = self.radar_active;
        self.radar_active = Some(active);
        if before != Some(false) || !active || !self.is_enabled(Kind::Nearby) {
            return None;
        }
        let nearby = nearby?;
        Some(Alert {
            kind: Kind::Nearby,
            title: "☔ Rain approaching Koseze".into(),
            body: format!(
                "Rain or snow {:.0} km to the {}{}.",
                nearby.km,
                nearby.from,
                if nearby.closer { ", and getting closer" } else { "" }
            ),
        })
    }

    /// Fires when Ljubljana air quality worsens to Poor (or escalates to Very/Extremely poor),
    /// and stays quiet until it clears back to Fair or Good.
    pub fn check_air_quality(&mut self, reading: &air_quality::Reading) -> Option<Alert> {
        let idx = reading.index()?;
        let is_bad = idx >= air_quality::Index::Poor;
        let is_clear = idx <= air_quality::Index::Fair;

        let Some(prev) = self.air_quality_active else {
            self.air_quality_active = Some(is_bad.then_some(idx));
            return None;
        };

        let (next, should_fire) = match prev {
            None => {
                if is_bad {
                    (Some(idx), true)
                } else {
                    (None, false)
                }
            }
            Some(alerted) => {
                if is_clear {
                    (None, false)
                } else if is_bad && idx > alerted {
                    (Some(idx), true)
                } else {
                    (Some(alerted), false)
                }
            }
        };
        self.air_quality_active = Some(next);

        if !should_fire || !self.is_enabled(Kind::AirQuality) {
            return None;
        }
        Some(Alert {
            kind: Kind::AirQuality,
            title: format!("🌫 {} air quality in Ljubljana", idx.label()),
            body: format!(
                "ARSO {} reports {} air quality ({}).",
                reading.station,
                idx.label().to_lowercase(),
                reading.short_detail()
            ),
        })
    }
}

fn alert(kind: Kind, c: &Conditions, fall: Option<f32>) -> Option<Alert> {
    let (title, body) = match kind {
        Kind::Frost => (
            "❄ Frost at Koseze".to_owned(),
            format!("The temperature has dropped to {:.1} °C.", c.temperature?),
        ),
        Kind::Wind => {
            let kmh = c.wind_kmh?;
            let from = if c.wind_from.is_empty() {
                String::new()
            } else {
                format!(" from the {}", c.wind_from)
            };
            (
                "🌬 Windy at Koseze".to_owned(),
                format!("{kmh:.0} km/h{from}, a {}.", beaufort(kmh)),
            )
        }
        Kind::Rain => {
            let title = if c.temperature.is_some_and(|t| t <= FROST_CLEARED) {
                "🌨 Rain or snow at Koseze"
            } else {
                "🌧 Rain at Koseze"
            };
            (
                title.to_owned(),
                format!("{:.1} mm in the last hour.", c.rain_last_hour?),
            )
        }
        Kind::Pressure => (
            "📉 Pressure falling fast".to_owned(),
            format!(
                "Down {:.1} hPa within {} hours, to {:.1} hPa. Unsettled weather may be on the way.",
                fall?,
                PRESSURE_PERIOD.as_secs() / 3600,
                c.pressure?
            ),
        ),
        Kind::Nearby | Kind::AirQuality => return None,
    };
    Some(Alert { kind, title, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn temperature(t: f32) -> Conditions {
        Conditions {
            temperature: Some(t),
            ..Conditions::default()
        }
    }

    fn kinds(alerts: &[Alert]) -> Vec<Kind> {
        alerts.iter().map(|a| a.kind).collect()
    }

    #[test]
    fn the_first_measurement_only_sets_the_baseline() {
        let mut watch = Watch::new(None);
        let now = Instant::now();
        assert!(watch.check(now, &temperature(-3.0)).is_empty());
        assert!(watch.check(now + 5 * MINUTE, &temperature(-3.5)).is_empty());
    }

    #[test]
    fn frost_fires_once_until_it_has_clearly_warmed_up() {
        let mut watch = Watch::new(None);
        let start = Instant::now();
        let temperatures = [2.0, 0.4, -0.2, 0.3, -0.1, 0.8, 1.2, -0.5];
        let fired_at: Vec<usize> = temperatures
            .iter()
            .enumerate()
            .filter(|&(i, &t)| {
                let alerts = watch.check(start + i as u32 * 5 * MINUTE, &temperature(t));
                kinds(&alerts) == [Kind::Frost]
            })
            .map(|(i, _)| i)
            .collect();
        assert_eq!(fired_at, [2, 7]);
    }

    #[test]
    fn missing_readings_keep_the_state() {
        let mut watch = Watch::new(None);
        let start = Instant::now();
        watch.check(start, &temperature(2.0));
        assert_eq!(
            kinds(&watch.check(start + MINUTE, &temperature(-1.0))),
            [Kind::Frost]
        );
        assert!(
            watch
                .check(start + 2 * MINUTE, &Conditions::default())
                .is_empty()
        );
        assert!(
            watch
                .check(start + 3 * MINUTE, &temperature(-1.0))
                .is_empty()
        );
    }

    #[test]
    fn rain_fires_when_it_starts() {
        let mut watch = Watch::new(None);
        let start = Instant::now();
        let rain = |mm| Conditions {
            rain_last_hour: Some(mm),
            temperature: Some(6.0),
            ..Conditions::default()
        };
        watch.check(start, &rain(0.0));
        let alerts = watch.check(start + 5 * MINUTE, &rain(0.3));
        assert_eq!(kinds(&alerts), [Kind::Rain]);
        assert_eq!(alerts[0].title, "🌧 Rain at Koseze");
        assert_eq!(alerts[0].body, "0.3 mm in the last hour.");
        assert!(watch.check(start + 10 * MINUTE, &rain(1.2)).is_empty());
        watch.check(start + 70 * MINUTE, &rain(0.0));
        assert_eq!(
            kinds(&watch.check(start + 75 * MINUTE, &rain(0.3))),
            [Kind::Rain]
        );
    }

    #[test]
    fn wind_names_the_direction_and_strength() {
        let mut watch = Watch::new(None);
        let start = Instant::now();
        let wind = |kmh| Conditions {
            wind_kmh: Some(kmh),
            wind_from: "northwest".to_owned(),
            ..Conditions::default()
        };
        watch.check(start, &wind(12.0));
        let alerts = watch.check(start + 5 * MINUTE, &wind(31.4));
        assert_eq!(
            alerts[0].body,
            "31 km/h from the northwest, a fresh breeze."
        );
        assert!(watch.check(start + 10 * MINUTE, &wind(24.0)).is_empty());
        assert!(watch.check(start + 15 * MINUTE, &wind(30.0)).is_empty());
    }

    #[test]
    fn pressure_falling_within_three_hours() {
        let mut watch = Watch::new(None);
        let start = Instant::now();
        let pressure = |hpa| Conditions {
            pressure: Some(hpa),
            ..Conditions::default()
        };
        // A slow fall of 0.5 hPa an hour, 1.5 hPa within 3 hours.
        for i in 0..=12 {
            let at = start + i * 30 * MINUTE;
            assert!(
                watch
                    .check(at, &pressure(1020.0 - i as f32 * 0.25))
                    .is_empty()
            );
        }
        // Then down to 3.2 hPa below the highest reading of the last 3 hours (1017.5 hPa).
        let at = start + 8 * 60 * MINUTE;
        let alerts = watch.check(at, &pressure(1014.3));
        assert_eq!(kinds(&alerts), [Kind::Pressure]);
        assert_eq!(
            alerts[0].body,
            "Down 3.2 hPa within 3 hours, to 1014.3 hPa. Unsettled weather may be on the way."
        );
    }

    #[test]
    fn disabled_alerts_stay_quiet() {
        let mut watch = Watch::new(Some("wind,rain"));
        assert!(!watch.is_enabled(Kind::Frost));
        let start = Instant::now();
        watch.check(start, &temperature(2.0));
        assert!(watch.check(start + MINUTE, &temperature(-1.0)).is_empty());
    }

    #[test]
    fn settings_round_trip() {
        let mut watch = Watch::new(None);
        assert_eq!(
            watch.settings(),
            "frost,wind,rain,pressure,nearby,air_quality"
        );
        watch.set_enabled(Kind::Wind, false);
        assert_eq!(watch.settings(), "frost,rain,pressure,nearby,air_quality");
        let restored = Watch::new(Some(&watch.settings()));
        assert_eq!(restored.enabled, watch.enabled);
        assert_eq!(Watch::new(Some("")).settings(), "!nearby,!air_quality");
        let legacy = Watch::new(Some("frost,wind,rain,pressure"));
        assert!(legacy.is_enabled(Kind::Nearby));
        assert!(legacy.is_enabled(Kind::AirQuality));
        watch.set_enabled(Kind::Nearby, false);
        watch.set_enabled(Kind::AirQuality, false);
        assert_eq!(
            watch.settings(),
            "frost,rain,pressure,!nearby,!air_quality"
        );
        let restored = Watch::new(Some(&watch.settings()));
        assert!(!restored.is_enabled(Kind::Nearby));
        assert!(!restored.is_enabled(Kind::AirQuality));
    }

    #[test]
    fn air_quality_alert_fires_on_poor_escalates_and_waits_for_clear() {
        let reading = |pm25: f32| air_quality::Reading {
            station: "LJ Bežigrad".into(),
            window: "17:00–18:00".into(),
            pm25: Some(pm25),
            pm10: Some(pm25 + 10.0),
            no2: None,
            o3: None,
            co: None,
        };
        let mut watch = Watch::new(None);
        // Baseline: Fair (15) does not alert.
        assert!(watch.check_air_quality(&reading(15.0)).is_none());
        // Crosses into Poor (35): fires once.
        let alert = watch.check_air_quality(&reading(35.0)).unwrap();
        assert_eq!(alert.kind, Kind::AirQuality);
        assert_eq!(alert.title, "🌫 Poor air quality in Ljubljana");
        assert!(alert.body.contains("PM2.5 35"));
        // Dips to Moderate (22) and returns to Poor (38): stays quiet (hysteresis).
        assert!(watch.check_air_quality(&reading(22.0)).is_none());
        assert!(watch.check_air_quality(&reading(38.0)).is_none());
        // Escalates to Very poor (60): fires escalation alert.
        let escalated = watch.check_air_quality(&reading(60.0)).unwrap();
        assert_eq!(escalated.title, "🌫 Very poor air quality in Ljubljana");
        // Clears to Fair (12), then worsens to Poor (30): fires again.
        assert!(watch.check_air_quality(&reading(12.0)).is_none());
        let again = watch.check_air_quality(&reading(30.0)).unwrap();
        assert_eq!(again.kind, Kind::AirQuality);
    }

    #[test]
    fn nearby_rain_fires_when_it_comes_closer() {
        let mut watch = Watch::new(None);
        let approaching = Nearby {
            km: 18.0,
            from: "west",
            closer: true,
            overhead: false,
        };
        assert!(watch.check_radar(Some(approaching)).is_none());
        watch.check_radar(None);
        let alert = watch.check_radar(Some(approaching)).unwrap();
        assert_eq!(alert.kind, Kind::Nearby);
        assert_eq!(
            alert.body,
            "Rain or snow 18 km to the west, and getting closer."
        );
        assert!(watch.check_radar(Some(approaching)).is_none());
        watch.check_radar(Some(Nearby {
            km: 60.0,
            from: "west",
            closer: false,
            overhead: false,
        }));
        assert_eq!(
            watch.check_radar(Some(approaching)).unwrap().kind,
            Kind::Nearby
        );
    }
}
