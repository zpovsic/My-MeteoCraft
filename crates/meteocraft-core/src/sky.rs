//! The current weather (sky and precipitation) as observed by ARSO, the Slovenian
//! Environment Agency, at Ljubljana Bežigrad, about 3 km east of Koseze. The Koseze
//! station only measures, it doesn't observe the sky.

pub mod icon;

use std::time::Duration;

use crate::station::{Reading, StationData, Wind};
use crate::time;

pub const SOURCE: &str = "ARSO · Ljubljana Bežigrad";
/// ARSO publishes a new observation every 10 minutes.
pub const PICKUP_PERIOD: Duration = Duration::from_secs(600);
/// ARSO publishes ~5 minutes after the valid time; older than this means it is stale too.
pub const STALE_AFTER: i64 = 40 * 60;
/// ARSO's forecast chart for Ljubljana.
pub const FORECAST_URL: &str = "https://vreme.arso.gov.si/napoved/Ljubljana/graf";
pub const SOURCE_URL: &str = "https://meteo.arso.gov.si/";
const OBSERVATION_URL: &str = "https://meteo.arso.gov.si/uploads/probase/www/observ/surface/text/sl/observationAms_LJUBL-ANA_BEZIGRAD_latest.xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    Clear,
    FewClouds,
    PartlyCloudy,
    MostlyCloudy,
    Overcast,
    Fog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precipitation {
    Drizzle,
    Rain,
    Sleet,
    Snow,
    Hail,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sky {
    pub cover: Cover,
    pub precipitation: Option<Precipitation>,
    pub thunder: bool,
    /// Showers fall from broken cloud, so the icon lets the sun or moon show.
    pub showers: bool,
    pub night: bool,
    /// Plain English, e.g. "Partly cloudy" or "Light rain showers".
    pub description: String,
    /// Local time of the observation, e.g. "7:10".
    pub observed: String,
}

/// Sunrise and sunset times for Ljubljana, in local minutes past midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SunTimes {
    pub sunrise_min: u32,
    pub sunset_min: u32,
}

impl SunTimes {
    pub fn sunrise(self) -> String {
        format!("{:02}:{:02}", self.sunrise_min / 60, self.sunrise_min % 60)
    }

    pub fn sunset(self) -> String {
        format!("{:02}:{:02}", self.sunset_min / 60, self.sunset_min % 60)
    }

    pub fn daylight(self) -> String {
        let mins = self.sunset_min.saturating_sub(self.sunrise_min);
        format!("{} h {:02} min", mins / 60, mins % 60)
    }
}

/// Extra surface readings published by ARSO Ljubljana Bežigrad that Koseze does not report.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Extras {
    /// Horizontal visibility in km (`<vis_val>`).
    pub visibility_km: Option<f32>,
    /// Air temperature 5 cm above ground in °C (`<t_5_cm>`), sensitive to ground frost.
    pub ground_temp_c: Option<f32>,
    /// Soil temperature at 5 cm depth in °C (`<tg_5_cm>`).
    pub soil_temp_c: Option<f32>,
    /// Global solar radiation in W/m² (`<gSunRad>`).
    pub solar_rad_wm2: Option<f32>,
    /// Diffuse solar radiation in W/m² (`<diffSunRad>`).
    pub diffuse_rad_wm2: Option<f32>,
    /// Station-level air pressure in hPa (`<p>`), alongside sea-level pressure (`<msl>`).
    pub station_pressure_hpa: Option<f32>,
}

impl Extras {
    pub fn has_any(self) -> bool {
        self.visibility_km.is_some()
            || self.ground_temp_c.is_some()
            || self.solar_rad_wm2.is_some()
    }
}

/// One directional snapshot from ARSO Ljubljana Bežigrad's 360° sky camera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebcamFeed {
    /// Compass code in uppercase, e.g. `"W"`, `"NW"`, `"N"`.
    pub direction: String,
    pub url: String,
    /// Local Ljubljana capture time (e.g. `"18:30"`), when readable from the filename.
    pub captured: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub sky: Option<Sky>,
    /// Measurements from ARSO Ljubljana Bežigrad, used as fallback when Koseze has no fresh data.
    pub station: Option<StationData>,
    /// Today's sunrise and sunset for Ljubljana from ARSO.
    pub sun: Option<SunTimes>,
    /// Visibility, 5 cm ground/soil temperature, solar radiation, and station pressure.
    pub extras: Extras,
    /// Directional live webcam snapshots around Ljubljana Bežigrad.
    pub webcams: Vec<WebcamFeed>,
}

pub fn fetch() -> Result<Observation, String> {
    let mut response = ureq::get(OBSERVATION_URL)
        .header(
            "User-Agent",
            concat!("meteocraft/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|e| e.to_string())?;
    let xml = response
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    parse_observation(&xml)
}

pub fn parse_observation(xml: &str) -> Result<Observation, String> {
    let sky = parse(xml).ok();
    let station = parse_station(xml);
    let sun = parse_sun(xml);
    let extras = parse_extras(xml);
    let webcams = parse_webcams(xml);
    if sky.is_none() && station.is_none() {
        return Err("ARSO reported no observation".into());
    }
    Ok(Observation {
        sky,
        station,
        sun,
        extras,
        webcams,
    })
}

fn parse_webcams(xml: &str) -> Vec<WebcamFeed> {
    let Some(base) = element(xml, "webcam_url_base").filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    let mut feeds = Vec::new();
    let mut rest = xml;
    const PREFIX: &str = "<webcam view-direction=\"";
    while let Some(start) = rest.find(PREFIX) {
        rest = &rest[start + PREFIX.len()..];
        let Some(dir_end) = rest.find("\">") else {
            break;
        };
        let direction = rest[..dir_end].trim().to_ascii_uppercase();
        rest = &rest[dir_end + 2..];
        let Some(end) = rest.find("</webcam>") else {
            break;
        };
        let rel = rest[..end].trim();
        rest = &rest[end + "</webcam>".len()..];
        if direction.is_empty() || rel.is_empty() {
            continue;
        }
        feeds.push(WebcamFeed {
            direction,
            captured: parse_webcam_clock(rel).unwrap_or_default(),
            url: format!("{base}{rel}"),
        });
    }
    feeds
}

/// Extracts `YYYYMMDD-HHMM` (UTC) from a filename like `siwc_20261203-1730_...` into local clock.
fn parse_webcam_clock(path: &str) -> Option<String> {
    let file = path.rsplit('/').next()?;
    let stamp = file.split('_').nth(1)?;
    let (date, hm) = stamp.split_once('-')?;
    if date.len() != 8 || hm.len() != 4 {
        return None;
    }
    let year: i64 = date[0..4].parse().ok()?;
    let month: i64 = date[4..6].parse().ok()?;
    let day: i64 = date[6..8].parse().ok()?;
    let hours: i64 = hm[0..2].parse().ok()?;
    let minutes: i64 = hm[2..4].parse().ok()?;
    let utc = time::days_from_civil(year, month, day) * 86_400 + hours * 3600 + minutes * 60;
    Some(time::ljubljana_clock(utc))
}

fn parse_extras(xml: &str) -> Extras {
    let num = |tag| element(xml, tag).and_then(|v| v.parse::<f32>().ok());
    Extras {
        visibility_km: num("vis_val"),
        ground_temp_c: num("t_5_cm"),
        soil_temp_c: num("tg_5_cm"),
        solar_rad_wm2: num("gSunRad"),
        diffuse_rad_wm2: num("diffSunRad"),
        station_pressure_hpa: num("p"),
    }
}

fn parse_sun(xml: &str) -> Option<SunTimes> {
    let (sunrise_min, _) = element(xml, "sunrise").and_then(time_of_day)?;
    let (sunset_min, _) = element(xml, "sunset").and_then(time_of_day)?;
    Some(SunTimes {
        sunrise_min,
        sunset_min,
    })
}

/// `nn_icon-wwsyn_icon` joins the cloud cover and the weather phenomenon with `_`,
/// e.g. `clear`, `FG`, `overcast_modRA` or `prevCloudy_lightSHSN`.
pub fn parse(xml: &str) -> Result<Sky, String> {
    let code = element(xml, "nn_icon-wwsyn_icon").unwrap_or_default();
    let mut cover = None;
    let mut phenomenon = None;
    for part in code.split('_').filter(|part| !part.is_empty()) {
        match cover_of(part) {
            Some(found) => cover = Some(found),
            None => phenomenon = Some(part),
        }
    }
    if cover.is_none() && phenomenon.is_none() {
        return Err("ARSO reported no sky observation".into());
    }

    let (intensity, base) = phenomenon.map_or((None, ""), split_intensity);
    if base == "FG" {
        cover = Some((Cover::Fog, "Fog"));
    }
    let (cover, cover_text) = cover.unwrap_or((Cover::Overcast, "Overcast"));
    let precipitation = if base.contains("RASN") {
        Some(Precipitation::Sleet)
    } else if base.contains("SN") {
        Some(Precipitation::Snow)
    } else if base.contains("GR") {
        Some(Precipitation::Hail)
    } else if base.contains("RA") {
        Some(Precipitation::Rain)
    } else if base.contains("DZ") {
        Some(Precipitation::Drizzle)
    } else {
        None
    };
    let thunder = base.starts_with("TS");
    let showers = base.starts_with("SH");

    let description = if thunder {
        "Thunderstorm".to_owned()
    } else if let Some(precipitation) = precipitation {
        let freezing = base.starts_with("FZ");
        let noun = match precipitation {
            Precipitation::Drizzle if freezing => "freezing drizzle",
            Precipitation::Drizzle => "drizzle",
            Precipitation::Rain if freezing => "freezing rain",
            Precipitation::Rain if showers => "rain showers",
            Precipitation::Rain => "rain",
            Precipitation::Sleet => "rain and snow",
            Precipitation::Snow if showers => "snow showers",
            Precipitation::Snow => "snow",
            Precipitation::Hail => "hail",
        };
        match intensity {
            Some("light") => format!("Light {noun}"),
            Some("heavy") => format!("Heavy {noun}"),
            _ => capitalize(noun),
        }
    } else {
        cover_text.to_owned()
    };

    let valid = element(xml, "valid").and_then(time_of_day);
    let night = match (
        valid,
        element(xml, "sunrise").and_then(time_of_day),
        element(xml, "sunset").and_then(time_of_day),
    ) {
        (Some((now, _)), Some((sunrise, _)), Some((sunset, _))) => now < sunrise || now >= sunset,
        _ => false,
    };

    Ok(Sky {
        cover,
        precipitation,
        thunder,
        showers,
        night,
        description,
        observed: valid.map(|(_, text)| text.to_owned()).unwrap_or_default(),
    })
}

fn cover_of(code: &str) -> Option<(Cover, &'static str)> {
    Some(match code {
        "clear" => (Cover::Clear, "Clear"),
        "mostClear" => (Cover::FewClouds, "Mostly clear"),
        "slightCloudy" => (Cover::FewClouds, "Slightly cloudy"),
        "partCloudy" => (Cover::PartlyCloudy, "Partly cloudy"),
        "modCloudy" => (Cover::PartlyCloudy, "Moderately cloudy"),
        "prevCloudy" => (Cover::MostlyCloudy, "Mostly cloudy"),
        "overcast" => (Cover::Overcast, "Overcast"),
        "FG" => (Cover::Fog, "Fog"),
        _ => return None,
    })
}

/// `lightRA` → (`light`, `RA`).
fn split_intensity(code: &str) -> (Option<&str>, &str) {
    ["light", "mod", "heavy"]
        .into_iter()
        .find_map(|intensity| Some((Some(intensity), code.strip_prefix(intensity)?)))
        .unwrap_or((None, code))
}

/// `26.10.2026 7:10 CET` → minutes since midnight and `7:10`.
fn time_of_day(stamp: &str) -> Option<(u32, &str)> {
    let time = stamp.split_whitespace().nth(1)?;
    let (hours, minutes) = time.split_once(':')?;
    Some((
        hours.parse::<u32>().ok()? * 60 + minutes.parse::<u32>().ok()?,
        time,
    ))
}

/// The text of the first `<name>…</name>`; empty elements are written `<name/>`.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let len = xml[start..].find(&format!("</{name}>"))?;
    Some(xml[start..start + len].trim())
}

/// Extracts weather measurements from the ARSO Bežigrad XML into a `StationData` so it
/// can stand in when the Koseze station has no fresh data.
pub fn parse_station(xml: &str) -> Option<StationData> {
    let temp: f32 = element(xml, "t")?.parse().ok()?;
    let dew_point: Option<f32> = element(xml, "td").and_then(|v| v.parse().ok());
    let humidity: Option<f32> = element(xml, "rh").and_then(|v| v.parse().ok());
    let pressure: Option<f32> = element(xml, "msl").and_then(|v| v.parse().ok());

    let speed_ms: Option<f32> = element(xml, "ff_val").and_then(|v| v.parse().ok());
    let speed_kmh: Option<f32> = speed_ms
        .map(|ms| ms * 3.6)
        .or_else(|| element(xml, "ff_val_kmh").and_then(|v| v.parse().ok()));
    let gust_kmh: Option<f32> = element(xml, "ffmax_val")
        .and_then(|v| v.parse::<f32>().ok())
        .map(|ms| ms * 3.6)
        .or_else(|| element(xml, "ffmax_val_kmh").and_then(|v| v.parse().ok()));
    let direction_deg: Option<f32> = element(xml, "dd_val").and_then(|v| v.parse().ok());
    let direction_point = element(xml, "dd_icon")
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| direction_deg.map(|deg| compass_point(deg).to_owned()))
        .unwrap_or_else(|| "—".to_owned());

    let feels_like = wind_chill(temp, speed_kmh.unwrap_or(0.0));
    let atmosphere = vec![
        Reading {
            label: "temperatura".to_owned(),
            value: format!("{temp:.1} °C"),
        },
        Reading {
            label: "zračni tlak".to_owned(),
            value: pressure.map_or_else(|| "—".to_owned(), |p| format!("{p:.1} hPa")),
        },
        Reading {
            label: "vlažnost zraka".to_owned(),
            value: humidity.map_or_else(|| "—".to_owned(), |h| format!("{h:.0}%")),
        },
        Reading {
            label: "rosišče".to_owned(),
            value: dew_point.map_or_else(|| "—".to_owned(), |d| format!("{d:.1} °C")),
        },
        Reading {
            label: "občutek mraza".to_owned(),
            value: format!("{feels_like:.1} °C"),
        },
    ];

    let wind = Wind {
        speed: match (speed_kmh, speed_ms) {
            (Some(kmh), Some(ms)) => format!("{kmh:.1} km/h ({ms:.2} m/s)"),
            (Some(kmh), None) => format!("{kmh:.1} km/h"),
            _ => "—".to_owned(),
        },
        speed_kmh,
        gust_kmh,
        direction: match direction_deg {
            Some(deg) => format!("{direction_point} oz. {deg:.0} °"),
            None => direction_point,
        },
        direction_deg,
    };

    let mut precipitation = Vec::new();
    if let Some(rain_1h) = element(xml, "tp_1h_acc").and_then(|v| v.parse::<f32>().ok()) {
        precipitation.push(Reading {
            label: "padavine v zadnji uri".to_owned(),
            value: format!("{rain_1h:.1} mm"),
        });
    } else if let Some(rain_10m) = element(xml, "rr_val").and_then(|v| v.parse::<f32>().ok()) {
        precipitation.push(Reading {
            label: "padavine v 10 min".to_owned(),
            value: format!("{rain_10m:.1} mm"),
        });
    }
    if let Some(rain_24h) = element(xml, "tp_24h_acc").and_then(|v| v.parse::<f32>().ok()) {
        precipitation.push(Reading {
            label: "padavine zadnjih 24h".to_owned(),
            value: format!("{rain_24h:.1} mm"),
        });
    } else if let Some(rain_12h) = element(xml, "tp_12h_acc").and_then(|v| v.parse::<f32>().ok()) {
        precipitation.push(Reading {
            label: "padavine zadnjih 12h".to_owned(),
            value: format!("{rain_12h:.1} mm"),
        });
    }
    let snow = element(xml, "snow")
        .and_then(|v| v.parse::<f32>().ok())
        .map_or_else(|| "—".to_owned(), |cm| format!("{cm:.0} cm"));
    precipitation.push(Reading {
        label: "višina snežne odeje".to_owned(),
        value: snow,
    });

    let valid = element(xml, "valid").unwrap_or_default();
    let last_measurement = format_valid_local(valid);
    let measured_at = element(xml, "valid_UTC")
        .and_then(parse_arso_utc)
        .or_else(|| parse_arso_local(valid));

    Some(StationData {
        last_measurement,
        measured_at,
        atmosphere,
        wind,
        precipitation,
        daily: Vec::new(),
        records: Vec::new(),
    })
}

/// Standard wind chill (°C) for temperatures at or below 10 °C and wind above 4.8 km/h.
pub(crate) fn wind_chill(temp_c: f32, wind_kmh: f32) -> f32 {
    if temp_c <= 10.0 && wind_kmh > 4.8 {
        let v = wind_kmh.powf(0.16);
        13.12 + 0.6215 * temp_c - 11.37 * v + 0.3965 * temp_c * v
    } else {
        temp_c
    }
}

fn compass_point(deg: f32) -> &'static str {
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    POINTS[((deg + 11.25).rem_euclid(360.0) / 22.5) as usize % 16]
}

/// `"03.12.2026 15:10 CET"` → `"03.12.2026 ob 15:10"`.
fn format_valid_local(valid: &str) -> String {
    let mut parts = valid.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some(date), Some(clock)) => format!("{date} ob {clock}"),
        _ => valid.to_owned(),
    }
}

/// `"03.12.2026 14:10 UTC"` → Unix seconds UTC.
fn parse_arso_utc(stamp: &str) -> Option<i64> {
    let (year, month, day, hours, minutes) = parse_arso_parts(stamp)?;
    Some(time::days_from_civil(year, month, day) * 86_400 + hours * 3600 + minutes * 60)
}

/// `"03.12.2026 15:10 CET"` → Unix seconds UTC (via Ljubljana local time).
fn parse_arso_local(stamp: &str) -> Option<i64> {
    let (year, month, day, hours, minutes) = parse_arso_parts(stamp)?;
    Some(time::ljubljana_to_unix(year, month, day, hours, minutes, 0))
}

fn parse_arso_parts(stamp: &str) -> Option<(i64, i64, i64, i64, i64)> {
    let mut parts = stamp.split_whitespace();
    let date = parts.next()?;
    let clock = parts.next()?;
    let mut date = date.split('.').map(|p| p.parse::<i64>().ok());
    let (day, month, year) = (date.next()??, date.next()??, date.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    let (hours, minutes) = clock.split_once(':')?;
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) {
        return None;
    }
    Some((year, month, day, hours, minutes))
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../tests/fixtures/arso-bezigrad.xml");

    fn observation(code: &str, valid: &str) -> String {
        format!(
            "<data><sunrise>26.10.2026 6:34 CET</sunrise><sunset>26.10.2026 16:57 CET</sunset>\
             <valid>26.10.2026 {valid} CET</valid><valid_day>Ponedeljek CET</valid_day>\
             <nn_icon-wwsyn_icon>{code}</nn_icon-wwsyn_icon><wwsyn_icon/></data>"
        )
    }

    #[test]
    fn parses_saved_observation() {
        let sky = parse(FIXTURE).unwrap();
        assert_eq!(sky.cover, Cover::Clear);
        assert_eq!(sky.precipitation, None);
        assert_eq!(sky.description, "Clear");
        assert_eq!(sky.observed, "7:20");
        assert!(!sky.night);

        let obs = parse_observation(FIXTURE).unwrap();
        let sun = obs.sun.expect("fixture includes sunrise and sunset");
        assert_eq!(sun.sunrise(), "06:34");
        assert_eq!(sun.sunset(), "16:57");
        assert_eq!(sun.daylight(), "10 h 23 min");
    }

    #[test]
    fn combines_cover_and_phenomenon() {
        let sky = parse(&observation("prevCloudy_lightSHSN", "12:00")).unwrap();
        assert_eq!(sky.cover, Cover::MostlyCloudy);
        assert_eq!(sky.precipitation, Some(Precipitation::Snow));
        assert!(sky.showers);
        assert_eq!(sky.description, "Light snow showers");

        let sky = parse(&observation("overcast_modRASN", "12:00")).unwrap();
        assert_eq!(sky.precipitation, Some(Precipitation::Sleet));
        assert_eq!(sky.description, "Rain and snow");

        let sky = parse(&observation("heavyTSRA", "12:00")).unwrap();
        assert_eq!(sky.cover, Cover::Overcast);
        assert!(sky.thunder);
        assert_eq!(sky.description, "Thunderstorm");
    }

    #[test]
    fn recognizes_fog_and_night() {
        let sky = parse(&observation("FG", "5:40")).unwrap();
        assert_eq!(sky.cover, Cover::Fog);
        assert_eq!(sky.description, "Fog");
        assert!(sky.night);
        assert!(parse(&observation("clear", "16:57")).unwrap().night);
    }

    #[test]
    fn rejects_missing_observation() {
        assert!(parse(&observation("", "12:00")).is_err());
        assert!(parse("<html>hello</html>").is_err());
    }

    #[test]
    fn parses_arso_fallback_measurements() {
        let obs = parse_observation(FIXTURE).unwrap();
        assert!(obs.sky.is_some());
        let data = obs.station.expect("ARSO measurements parse");
        assert_eq!(data.last_measurement, "26.10.2026 ob 7:20");
        assert_eq!(
            data.measured_at.map(time::ljubljana_clock).as_deref(),
            Some("07:20")
        );
        assert_eq!(data.reading("temperatura").unwrap().value, "2.5 °C");
        assert_eq!(data.reading("rosišče").unwrap().value, "1.6 °C");
        assert_eq!(data.reading("vlažnost").unwrap().value, "94%");
        assert_eq!(data.reading("zračni tlak").unwrap().value, "1022.7 hPa");
        assert_eq!(data.reading("občutek mraza").unwrap().value, "2.5 °C");
        assert_eq!(data.wind.direction, "E oz. 80 °");
        assert_eq!(data.wind.direction_deg, Some(80.0));
        assert!((data.wind.speed_kmh.unwrap() - 0.73 * 3.6).abs() < 0.05);
        assert!((data.wind.gust_kmh.unwrap() - 1.26 * 3.6).abs() < 0.05);
        assert_eq!(data.precipitation("padavine v 10 min").unwrap().value, "0.0 mm");
        assert_eq!(data.precipitation("padavine zadnjih 12h").unwrap().value, "0.0 mm");
        assert_eq!(data.precipitation("višina snežne odeje").unwrap().value, "0 cm");
        assert_eq!(obs.extras.visibility_km, Some(30.0));
        assert_eq!(obs.extras.ground_temp_c, Some(-0.1));
        assert_eq!(obs.extras.soil_temp_c, Some(9.2));
        assert_eq!(obs.extras.solar_rad_wm2, Some(62.0));
        assert_eq!(obs.extras.diffuse_rad_wm2, Some(28.0));
        assert_eq!(obs.extras.station_pressure_hpa, Some(985.9));
        assert!(obs.extras.has_any());
        assert_eq!(obs.webcams.len(), 8);
        let west = obs.webcams.iter().find(|w| w.direction == "W").unwrap();
        assert_eq!(west.captured, "07:20");
        assert!(west.url.starts_with("https://meteo.arso.gov.si/uploads/probase/www/observ/webcam/"));
        assert!(west.url.ends_with("_w.jpg"));
    }

    #[test]
    fn wind_chill_applies_when_cold_and_windy() {
        assert!((wind_chill(-5.0, 20.0) - (-11.6)).abs() < 0.2);
        assert_eq!(wind_chill(-5.0, 3.0), -5.0);
        assert_eq!(wind_chill(15.0, 25.0), 15.0);
    }
}
