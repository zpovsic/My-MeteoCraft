//! Shared weather engine for MeteoCraft (desktop and Android):
//! station scraping, ARSO observations/fallback/air quality/webcams, RRDtool & ARSO
//! 24-hour history, offline astronomy, EUMETSAT clouds & RainViewer radar, maps, and alerts.

pub mod air_quality;
pub mod alerts;
pub mod history;
pub mod map;
pub mod moon;
pub mod sky;
pub mod station;
pub mod time;
pub mod weather_map;

use station::{Freshness, StationData};

/// Which station's readings are currently shown on the dashboard.
pub enum ActiveData<'a> {
    /// Fresh readings from Ljubljana Koseze.
    Koseze(&'a StationData),
    /// Koseze is stale or unreachable; showing live readings from ARSO Ljubljana Bežigrad.
    ArsoFallback {
        arso: &'a StationData,
        /// The last Koseze snapshot, if one was received.
        koseze: Option<&'a StationData>,
    },
    /// Koseze is stale and no fresh ARSO fallback is available either.
    StaleKoseze(&'a StationData, Freshness),
}

pub fn select_active_data<'a>(
    data: Option<&'a StationData>,
    arso: Option<&'a StationData>,
    has_error: bool,
    now: i64,
) -> Option<ActiveData<'a>> {
    let fresh_arso = || arso.filter(|a| a.freshness_within(now, sky::STALE_AFTER).is_fresh());
    if let Some(koseze) = data {
        let freshness = koseze.freshness(now);
        if freshness.is_fresh() {
            return Some(ActiveData::Koseze(koseze));
        }
        if let Some(arso) = fresh_arso() {
            return Some(ActiveData::ArsoFallback {
                arso,
                koseze: Some(koseze),
            });
        }
        return Some(ActiveData::StaleKoseze(koseze, freshness));
    }
    if has_error
        && let Some(arso) = fresh_arso()
    {
        return Some(ActiveData::ArsoFallback { arso, koseze: None });
    }
    None
}

pub fn value_of(reading: Option<&station::Reading>) -> &str {
    reading.map_or("—", |r| r.value.as_str())
}

/// The leading number of a value such as "8.6 °C" or "86%".
pub fn number(value: &str) -> Option<f32> {
    value
        .split_whitespace()
        .next()?
        .trim_end_matches('%')
        .parse()
        .ok()
}

/// A short plain-English summary, e.g. "Cool and humid".
pub fn conditions(data: &StationData) -> String {
    let temp = number(value_of(data.reading("temperatura")));
    let feel = match temp {
        Some(t) if t < 0.0 => "Freezing",
        Some(t) if t < 8.0 => "Cold",
        Some(t) if t < 15.0 => "Cool",
        Some(t) if t < 22.0 => "Mild",
        Some(t) if t < 28.0 => "Warm",
        Some(_) => "Hot",
        None => "No reading",
    };
    let raining = number(value_of(
        data.precipitation("padavine v zadnji uri")
            .or_else(|| data.precipitation("padavine v 10 min")),
    ))
    .is_some_and(|mm| mm > 0.0);
    let humid = number(value_of(data.reading("vlažnost"))).is_some_and(|h| h >= 85.0);
    match (raining, humid) {
        (true, _) => format!("{feel}, rain falling"),
        (false, true) => format!("{feel} and humid"),
        (false, false) => feel.to_owned(),
    }
}

pub fn beaufort(kmh: f32) -> &'static str {
    const SCALE: [(f32, &str); 12] = [
        (1.0, "calm"),
        (6.0, "light air"),
        (12.0, "light breeze"),
        (20.0, "gentle breeze"),
        (29.0, "moderate breeze"),
        (39.0, "fresh breeze"),
        (50.0, "strong breeze"),
        (62.0, "near gale"),
        (75.0, "gale"),
        (89.0, "strong gale"),
        (103.0, "storm"),
        (118.0, "violent storm"),
    ];
    SCALE
        .iter()
        .find(|(limit, _)| kmh < *limit)
        .map_or("hurricane", |(_, name)| name)
}

pub fn direction_name(point: &str) -> &str {
    match point {
        "N" => "north",
        "NNE" => "north-northeast",
        "NE" => "northeast",
        "ENE" => "east-northeast",
        "E" => "east",
        "ESE" => "east-southeast",
        "SE" => "southeast",
        "SSE" => "south-southeast",
        "S" => "south",
        "SSW" => "south-southwest",
        "SW" => "southwest",
        "WSW" => "west-southwest",
        "W" => "west",
        "WNW" => "west-northwest",
        "NW" => "northwest",
        "NNW" => "north-northwest",
        other => other,
    }
}

/// English names for the Slovenian labels used on the station page.
/// Unknown labels are shown as-is.
pub fn english(label: &str) -> &str {
    match label {
        "temperatura" => "temperature",
        "zračni tlak" | "tlak" => "air pressure",
        "vlažnost zraka" | "vlaga" => "humidity",
        "rosišče" => "dew point",
        "občutek mraza" => "wind chill",
        "toplotni indeks" => "heat index",
        "hitrost vetra" => "wind speed",
        "sunek vetra" => "wind gust",
        "padavine v zadnji uri" => "precipitation, last hour",
        "padavine zadnjih 24h" => "precipitation, last 24 h",
        "padavine v 1h" => "precipitation in 1 h",
        "padavine v 24h" => "precipitation in 24 h",
        "višina snežne odeje" => "snow depth",
        "najzgodnejše sneženje in snežna odeja" => "earliest snowfall",
        "najpoznejše sneženje in snežne odeja" => "latest snowfall",
        other => other,
    }
}

/// Maps a temperature in °C to an sRGB color running from icy blue to hot red.
pub fn temperature_rgb(celsius: f32) -> [u8; 3] {
    const STOPS: [(f32, [u8; 3]); 6] = [
        (-15.0, [165, 180, 252]),
        (0.0, [96, 165, 250]),
        (10.0, [45, 212, 191]),
        (20.0, [250, 204, 21]),
        (28.0, [251, 146, 60]),
        (35.0, [239, 68, 68]),
    ];
    let (first, last) = (STOPS[0], STOPS[STOPS.len() - 1]);
    if celsius <= first.0 {
        return first.1;
    }
    STOPS
        .windows(2)
        .find(|w| celsius <= w[1].0)
        .map(|w| {
            let t = (celsius - w[0].0) / (w[1].0 - w[0].0);
            [
                lerp_u8(w[0].1[0], w[1].1[0], t),
                lerp_u8(w[0].1[1], w[1].1[1], t),
                lerp_u8(w[0].1[2], w[1].1[2], t),
            ]
        })
        .unwrap_or(last.1)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}
