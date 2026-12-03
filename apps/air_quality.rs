//! Hourly air quality measurements for Ljubljana from ARSO (the Slovenian Environment
//! Agency), classified using the European Air Quality Index (EAQI).

use std::time::Duration;

use eframe::egui::Color32;

use crate::theme;

/// ARSO updates hourly around :45; checking every 30 minutes catches new readings promptly.
pub const PICKUP_PERIOD: Duration = Duration::from_secs(30 * 60);
const URL: &str = "https://www.arso.gov.si/xml/zrak/ones_zrak_urni_podatki_zadnji.xml";

/// Station preference order around Koseze: urban background first, then nearby Ljubljana sites.
const PREFERRED_STATIONS: [&str; 3] = ["E403", "E405", "E404"];

/// European Air Quality Index (EEA) bands, ordered from cleanest to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Index {
    Good,
    Fair,
    Moderate,
    Poor,
    VeryPoor,
    ExtremelyPoor,
}

impl Index {
    pub fn label(self) -> &'static str {
        match self {
            Self::Good => "Good",
            Self::Fair => "Fair",
            Self::Moderate => "Moderate",
            Self::Poor => "Poor",
            Self::VeryPoor => "Very poor",
            Self::ExtremelyPoor => "Extremely poor",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Good => theme::GOOD,
            Self::Fair => Color32::from_rgb(132, 204, 22),
            Self::Moderate => theme::WARM,
            Self::Poor => Color32::from_rgb(249, 115, 22),
            Self::VeryPoor => theme::BAD,
            Self::ExtremelyPoor => Color32::from_rgb(192, 132, 252),
        }
    }

    /// Position along the 6-level EAQI scale (`1/6` .. `1.0`).
    pub fn fraction(self) -> f32 {
        let step = match self {
            Self::Good => 1.0,
            Self::Fair => 2.0,
            Self::Moderate => 3.0,
            Self::Poor => 4.0,
            Self::VeryPoor => 5.0,
            Self::ExtremelyPoor => 6.0,
        };
        step / 6.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub station: String,
    /// Local observation hour, e.g. `"17:00–18:00"`.
    pub window: String,
    /// Fine particulate matter (µg/m³).
    pub pm25: Option<f32>,
    /// Coarse particulate matter (µg/m³).
    pub pm10: Option<f32>,
    /// Nitrogen dioxide (µg/m³).
    pub no2: Option<f32>,
    /// Ground-level ozone (µg/m³).
    pub o3: Option<f32>,
    /// Carbon monoxide (mg/m³).
    pub co: Option<f32>,
}

impl Reading {
    /// Overall European Air Quality Index: the worst band among available pollutants.
    pub fn index(&self) -> Option<Index> {
        [
            self.pm25.map(|v| band(v, [10.0, 20.0, 25.0, 50.0, 75.0])),
            self.pm10.map(|v| band(v, [20.0, 40.0, 50.0, 100.0, 150.0])),
            self.no2.map(|v| band(v, [40.0, 90.0, 120.0, 230.0, 340.0])),
            self.o3.map(|v| band(v, [50.0, 100.0, 130.0, 240.0, 380.0])),
        ]
        .into_iter()
        .flatten()
        .max()
    }

    /// Compact summary line for the dashboard tile, e.g. `"PM2.5 43 · PM10 53 µg/m³"`.
    pub fn short_detail(&self) -> String {
        let mut parts = Vec::new();
        if let Some(v) = self.pm25 {
            parts.push(format!("PM2.5 {v:.0}"));
        }
        if let Some(v) = self.pm10 {
            parts.push(format!("PM10 {v:.0}"));
        }
        if parts.is_empty() {
            if let Some(v) = self.no2 {
                parts.push(format!("NO₂ {v:.0}"));
            }
            if let Some(v) = self.o3 {
                parts.push(format!("O₃ {v:.0}"));
            }
        }
        if parts.is_empty() {
            self.station.clone()
        } else {
            format!("{} µg/m³", parts.join(" · "))
        }
    }

    /// Detailed breakdown for the hover tooltip.
    pub fn tooltip(&self) -> String {
        let mut lines = Vec::new();
        if self.window.is_empty() {
            lines.push(format!("ARSO · {}", self.station));
        } else {
            lines.push(format!("ARSO · {} ({})", self.station, self.window));
        }
        if let Some(v) = self.pm25 {
            lines.push(format!("PM2.5: {v:.0} µg/m³"));
        }
        if let Some(v) = self.pm10 {
            lines.push(format!("PM10: {v:.0} µg/m³"));
        }
        if let Some(v) = self.no2 {
            lines.push(format!("NO₂: {v:.0} µg/m³"));
        }
        if let Some(v) = self.o3 {
            lines.push(format!("O₃: {v:.0} µg/m³"));
        }
        if let Some(v) = self.co {
            lines.push(format!("CO: {v:.1} mg/m³"));
        }
        lines.push("Scale: European Air Quality Index (EEA)".to_owned());
        lines.join("\n")
    }
}

pub fn fetch() -> Result<Reading, String> {
    let mut response = ureq::get(URL)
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
    parse(&xml)
}

/// Parses ARSO's hourly air-quality XML and returns the best available Ljubljana reading.
pub fn parse(xml: &str) -> Result<Reading, String> {
    let mut stations: Vec<(&str, Reading)> = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<postaja ") {
        rest = &rest[start..];
        let Some(end) = rest.find("</postaja>") else {
            break;
        };
        let block = &rest[..end];
        rest = &rest[end + "</postaja>".len()..];

        let Some(code) = attr(block, "sifra") else {
            continue;
        };
        if !PREFERRED_STATIONS.contains(&code) {
            continue;
        }
        let station = element(block, "merilno_mesto")
            .unwrap_or("Ljubljana")
            .to_owned();
        let window = format_window(element(block, "datum_od"), element(block, "datum_do"));
        let reading = Reading {
            station,
            window,
            pm25: number(block, "pm2.5"),
            pm10: number(block, "pm10"),
            no2: number(block, "no2"),
            o3: number(block, "o3"),
            co: number(block, "co"),
        };
        stations.push((code, reading));
    }

    for wanted in PREFERRED_STATIONS {
        if let Some((_, reading)) = stations
            .iter()
            .find(|(code, r)| *code == wanted && r.index().is_some())
        {
            return Ok(reading.clone());
        }
    }

    Err("ARSO air quality XML contained no Ljubljana readings".into())
}

fn band(value: f32, cutoffs: [f32; 5]) -> Index {
    if value <= cutoffs[0] {
        Index::Good
    } else if value <= cutoffs[1] {
        Index::Fair
    } else if value <= cutoffs[2] {
        Index::Moderate
    } else if value <= cutoffs[3] {
        Index::Poor
    } else if value <= cutoffs[4] {
        Index::VeryPoor
    } else {
        Index::ExtremelyPoor
    }
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let header = tag.split('>').next()?;
    let needle = format!("{name}=\"");
    let start = header.find(&needle)? + needle.len();
    let len = header[start..].find('"')?;
    Some(&header[start..start + len])
}

fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = xml.find(&open)? + open.len();
    let len = xml[start..].find(&close)?;
    let value = xml[start..start + len].trim();
    (!value.is_empty()).then_some(value)
}

fn number(xml: &str, name: &str) -> Option<f32> {
    let raw = element(xml, name)?;
    // ARSO marks below-detection-limit values as "&lt;2" or "<2".
    let cleaned = raw
        .trim_start_matches("&lt;")
        .trim_start_matches('<')
        .trim();
    cleaned.parse().ok()
}

/// `"2026-12-03 17:00"` and `"2026-12-03 18:00"` → `"17:00–18:00"`.
fn format_window(from: Option<&str>, to: Option<&str>) -> String {
    fn clock(s: Option<&str>) -> Option<&str> {
        s.and_then(|t| t.split_whitespace().nth(1))
    }
    match (clock(from), clock(to)) {
        (Some(a), Some(b)) => format!("{a}–{b}"),
        (Some(a), None) => a.to_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<arsopodatki verzija="1.5">
<postaja sifra="E403"><merilno_mesto>LJ Bežigrad</merilno_mesto><datum_od>2026-12-03 17:00</datum_od><datum_do>2026-12-03 18:00</datum_do><co>0.5</co><o3>2</o3><no2></no2><pm10>53</pm10><pm2.5>43</pm2.5></postaja>
<postaja sifra="E405"><merilno_mesto>LJ Celovška</merilno_mesto><datum_od>2026-12-03 17:00</datum_od><datum_do>2026-12-03 18:00</datum_do><no2>59</no2><pm10>49</pm10><pm2.5>39</pm2.5></postaja>
</arsopodatki>"#;

    #[test]
    fn parses_ljubljana_bezigrad_and_classifies_eaqi() {
        let reading = parse(SAMPLE).unwrap();
        assert_eq!(reading.station, "LJ Bežigrad");
        assert_eq!(reading.window, "17:00–18:00");
        assert_eq!(reading.pm25, Some(43.0));
        assert_eq!(reading.pm10, Some(53.0));
        assert_eq!(reading.o3, Some(2.0));
        assert_eq!(reading.no2, None);
        assert_eq!(reading.co, Some(0.5));
        assert_eq!(reading.index(), Some(Index::Poor));
        assert_eq!(reading.short_detail(), "PM2.5 43 · PM10 53 µg/m³");
        assert!(reading.tooltip().contains("17:00–18:00"));
    }

    #[test]
    fn falls_back_to_celovska_when_bezigrad_has_no_readings() {
        let xml = r#"<arsopodatki>
<postaja sifra="E403"><merilno_mesto>LJ Bežigrad</merilno_mesto><pm10></pm10><pm2.5></pm2.5></postaja>
<postaja sifra="E405"><merilno_mesto>LJ Celovška</merilno_mesto><datum_od>2026-12-03 17:00</datum_od><datum_do>2026-12-03 18:00</datum_do><no2>59</no2><pm10>&lt;2</pm10><pm2.5>8</pm2.5></postaja>
</arsopodatki>"#;
        let reading = parse(xml).unwrap();
        assert_eq!(reading.station, "LJ Celovška");
        assert_eq!(reading.pm10, Some(2.0));
        // PM2.5 (8) and PM10 (2) are Good, but NO2 (59) is Fair → overall Fair.
        assert_eq!(reading.index(), Some(Index::Fair));
    }

    #[test]
    fn classifies_all_eaqi_bands_by_worst_pollutant() {
        let base = Reading {
            station: "LJ Bežigrad".into(),
            window: String::new(),
            pm25: Some(5.0),
            pm10: Some(12.0),
            no2: Some(15.0),
            o3: Some(30.0),
            co: None,
        };
        assert_eq!(base.index(), Some(Index::Good));

        let moderate = Reading { pm25: Some(22.0), ..base.clone() };
        assert_eq!(moderate.index(), Some(Index::Moderate));

        let very_poor = Reading { pm10: Some(120.0), ..base.clone() };
        assert_eq!(very_poor.index(), Some(Index::VeryPoor));

        let extreme = Reading { pm25: Some(90.0), ..base };
        assert_eq!(extreme.index(), Some(Index::ExtremelyPoor));
    }

    #[test]
    fn rejects_xml_without_ljubljana_readings() {
        assert!(parse("<arsopodatki></arsopodatki>").is_err());
    }
}
