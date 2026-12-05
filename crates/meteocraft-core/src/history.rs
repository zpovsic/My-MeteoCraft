//! The last 24 hours of measurements. For Ljubljana Koseze the station publishes them
//! only as graph images, so the values are read back out of the images. When falling back
//! to ARSO Ljubljana Bežigrad, the values come directly from ARSO's 48-hour history table.

mod digitize;

pub use digitize::Point;

use crate::{sky, station, time};

/// ARSO Ljubljana Bežigrad 48-hour observation history (10-minute intervals).
const ARSO_HISTORY_URL: &str = "https://meteo.arso.gov.si/uploads/probase/www/observ/surface/text/sl/observationAms_LJUBL-ANA_BEZIGRAD_history.html";
const WINDOW_MINUTES: i64 = 24 * 60;

/// The station's graphs, and the line colors of the series drawn in each.
const TEMPERATURE_GRAPH: &str = "graf.png";
const TEMPERATURE: [u8; 3] = [0x00, 0x00, 0xa4];
const WIND_CHILL: [u8; 3] = [0xff, 0xcc, 0x00];
const HEAT_INDEX: [u8; 3] = [0xff, 0x00, 0x00];
const PRESSURE_GRAPH: &str = "graf_tlak.png";
const PRESSURE: [u8; 3] = [0x99, 0x00, 0xcc];
const HUMIDITY_GRAPH: &str = "graf_hum.png";
const HUMIDITY: [u8; 3] = [0xff, 0x33, 0x00];

#[derive(Debug, Clone)]
pub struct History {
    pub temperature: Vec<Point>,
    /// Only where it differs from the temperature; the graph draws it underneath.
    pub wind_chill: Vec<Point>,
    /// Likewise, only where it differs from the temperature.
    pub heat_index: Vec<Point>,
    pub pressure: Vec<Point>,
    pub humidity: Vec<Point>,
    /// Today's min/max/avg (since 00:00 Ljubljana time) when computed from ARSO history.
    pub today: Vec<station::DailyStat>,
}

/// Barometric pressure change over the last 3 hours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressureTrend {
    /// Change in hPa (`latest - three_hours_ago`).
    pub delta_hpa: f32,
}

impl PressureTrend {
    pub fn arrow(self) -> &'static str {
        if self.delta_hpa >= 0.5 {
            "↑"
        } else if self.delta_hpa <= -0.5 {
            "↓"
        } else {
            "→"
        }
    }

    pub fn label(self) -> &'static str {
        if self.delta_hpa >= 1.5 {
            "rising fast"
        } else if self.delta_hpa >= 0.5 {
            "rising"
        } else if self.delta_hpa <= -1.5 {
            "falling fast"
        } else if self.delta_hpa <= -0.5 {
            "falling"
        } else {
            "steady"
        }
    }

    /// Compact readout, e.g. `"↗ +1.4 hPa · rising (3 h)"`.
    pub fn summary(self) -> String {
        let sign = if self.delta_hpa >= 0.05 { "+" } else { "" };
        format!(
            "{} {sign}{:.1} hPa · {} (3 h)",
            self.arrow(),
            self.delta_hpa,
            self.label()
        )
    }
}

impl History {
    pub fn today_stat(&self, needle: &str) -> Option<&station::DailyStat> {
        self.today.iter().find(|s| s.label.contains(needle))
    }

    /// Sea-level pressure change over the last ~3 hours (matching within ±25 min of 180 min ago).
    pub fn pressure_trend_3h(&self) -> Option<PressureTrend> {
        let latest = self.pressure.last()?;
        let target = latest.minutes - 180.0;
        let past = self
            .pressure
            .iter()
            .filter(|p| (p.minutes - target).abs() <= 25.0)
            .min_by(|a, b| {
                (a.minutes - target)
                    .abs()
                    .total_cmp(&(b.minutes - target).abs())
            })?;
        Some(PressureTrend {
            delta_hpa: latest.value - past.value,
        })
    }
}

pub fn fetch() -> Result<History, String> {
    let [temperature, wind_chill, heat_index] =
        read(TEMPERATURE_GRAPH, [TEMPERATURE, WIND_CHILL, HEAT_INDEX])?;
    let [pressure] = read(PRESSURE_GRAPH, [PRESSURE])?;
    let [humidity] = read(HUMIDITY_GRAPH, [HUMIDITY])?;
    if temperature.is_empty() {
        return Err("the temperature graph shows no data".into());
    }
    Ok(History {
        temperature,
        wind_chill,
        heat_index,
        pressure,
        humidity,
        today: Vec::new(),
    })
}

fn read<const N: usize>(graph: &str, colors: [[u8; 3]; N]) -> Result<[Vec<Point>; N], String> {
    let failed = |e: &dyn std::fmt::Display| format!("{graph}: {e}");
    let bytes = ureq::get(station::image_url(graph))
        .call()
        .and_then(|mut response| response.body_mut().read_to_vec())
        .map_err(|e| failed(&e))?;
    let image = image::load_from_memory(&bytes)
        .map_err(|e| failed(&e))?
        .to_rgb8();
    let traces = digitize::digitize(&image, &colors).map_err(|e| failed(&e))?;
    Ok(traces.try_into().expect("one trace per color"))
}

/// Fetches the last 24 hours of 10-minute measurements from ARSO Ljubljana Bežigrad.
pub fn fetch_arso() -> Result<History, String> {
    let body = ureq::get(ARSO_HISTORY_URL)
        .call()
        .and_then(|mut response| response.body_mut().read_to_string())
        .map_err(|e| format!("ARSO history: {e}"))?;
    parse_arso_history(&body)
}

struct ArsoRow {
    /// UTC minutes since epoch, used for chronological ordering and 24-hour windowing.
    sort_minutes: i64,
    /// Local Ljubljana day number (`time::days_from_civil`).
    local_day: i64,
    /// Local Ljubljana minutes past midnight (`0..1440`).
    local_clock: i64,
    temp: Option<f32>,
    humidity: Option<f32>,
    wind_kmh: Option<f32>,
    pressure: Option<f32>,
}

/// Parses ARSO's `observationAms_*_history.html` table into a 24-hour `History`.
pub fn parse_arso_history(html: &str) -> Result<History, String> {
    let mut rows = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<tr") {
        rest = &rest[start..];
        let Some(end) = rest.find("</tr>") else {
            break;
        };
        let row_html = &rest[..end];
        rest = &rest[end + "</tr>".len()..];

        let Some(valid) = hidden_cell(row_html, "valid") else {
            continue;
        };
        let Some((local_day, local_clock)) = parse_local_stamp(valid) else {
            continue;
        };
        let sort_minutes = hidden_cell(row_html, "valid_UTC")
            .and_then(parse_utc_stamp)
            .unwrap_or(local_day * 1440 + local_clock);
        let temp = hidden_cell(row_html, "t").and_then(|v| v.parse::<f32>().ok());
        let humidity = hidden_cell(row_html, "rh").and_then(|v| v.parse::<f32>().ok());
        let wind_kmh = hidden_cell(row_html, "ffavg_val").and_then(|v| v.parse::<f32>().ok());
        let pressure = hidden_cell(row_html, "msl").and_then(|v| v.parse::<f32>().ok());

        rows.push(ArsoRow {
            sort_minutes,
            local_day,
            local_clock,
            temp,
            humidity,
            wind_kmh,
            pressure,
        });
    }

    if rows.is_empty() {
        return Err("ARSO history contained no observation rows".into());
    }

    rows.sort_by_key(|r| r.sort_minutes);
    rows.dedup_by_key(|r| r.sort_minutes);

    let latest = rows.last().expect("non-empty").sort_minutes;
    let latest_day = rows.last().expect("non-empty").local_day;
    let cutoff = latest - WINDOW_MINUTES;
    rows.retain(|r| r.sort_minutes >= cutoff);

    let base_day = rows.first().expect("non-empty").local_day;
    let mut temperature = Vec::with_capacity(rows.len());
    let mut wind_chill = Vec::new();
    let mut heat_index = Vec::new();
    let mut pressure = Vec::with_capacity(rows.len());
    let mut humidity = Vec::with_capacity(rows.len());

    let mut today_temp = Vec::new();
    let mut today_pressure = Vec::new();
    let mut today_humidity = Vec::new();

    for row in rows {
        let minutes = ((row.local_day - base_day) * 1440 + row.local_clock) as f64;
        let is_today = row.local_day == latest_day;
        if let Some(t) = row.temp {
            temperature.push(Point { minutes, value: t });
            if is_today {
                today_temp.push(t);
            }
            if let Some(kmh) = row.wind_kmh {
                let wc = sky::wind_chill(t, kmh);
                if t - wc >= 0.3 {
                    wind_chill.push(Point { minutes, value: wc });
                }
            }
            if let Some(rh) = row.humidity
                && let Some(hi) = heat_index_c(t, rh)
                && hi - t >= 0.5
            {
                heat_index.push(Point { minutes, value: hi });
            }
        }
        if let Some(p) = row.pressure {
            pressure.push(Point { minutes, value: p });
            if is_today {
                today_pressure.push(p);
            }
        }
        if let Some(rh) = row.humidity {
            humidity.push(Point { minutes, value: rh });
            if is_today {
                today_humidity.push(rh);
            }
        }
    }

    if temperature.is_empty() {
        return Err("ARSO history contained no temperature readings".into());
    }

    let mut today = Vec::new();
    if let Some(stat) = summarize_today("temperatura", &today_temp, |v| format!("{v:.1} °C")) {
        today.push(stat);
    }
    if let Some(stat) = summarize_today("tlak", &today_pressure, |v| format!("{v:.1} hPa")) {
        today.push(stat);
    }
    if let Some(stat) = summarize_today("vlaga", &today_humidity, |v| format!("{v:.0}%")) {
        today.push(stat);
    }

    Ok(History {
        temperature,
        wind_chill,
        heat_index,
        pressure,
        humidity,
        today,
    })
}

fn summarize_today(
    label: &str,
    values: &[f32],
    fmt: impl Fn(f32) -> String,
) -> Option<station::DailyStat> {
    if values.is_empty() {
        return None;
    }
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let avg = values.iter().sum::<f32>() / values.len() as f32;
    Some(station::DailyStat {
        label: label.to_owned(),
        min: Some(fmt(min)),
        max: Some(fmt(max)),
        avg: Some(fmt(avg)),
    })
}

/// Extracts text inside `<td ... id="{id}">...</td>`.
fn hidden_cell<'a>(row: &'a str, id: &str) -> Option<&'a str> {
    let needle = format!("id=\"{id}\">");
    let start = row.find(&needle)? + needle.len();
    let rest = &row[start..];
    let end = rest.find("</td>")?;
    let value = rest[..end].trim();
    (!value.is_empty()).then_some(value)
}

/// `"03.12.2026 15:30 CET"` → `(days_from_civil, minutes_past_midnight)`.
fn parse_local_stamp(stamp: &str) -> Option<(i64, i64)> {
    let mut parts = stamp.split_whitespace();
    let date = parts.next()?;
    let clock = parts.next()?;
    let mut d = date.split('.').map(|p| p.parse::<i64>().ok());
    let (day, month, year) = (d.next()??, d.next()??, d.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    let (hours, minutes) = clock.split_once(':')?;
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) {
        return None;
    }
    Some((time::days_from_civil(year, month, day), hours * 60 + minutes))
}

/// `"2026-12-03 14:30"` → UTC minutes since Unix epoch.
fn parse_utc_stamp(stamp: &str) -> Option<i64> {
    let mut parts = stamp.split_whitespace();
    let date = parts.next()?;
    let clock = parts.next()?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (d.next()??, d.next()??, d.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    let (hours, minutes) = clock.split_once(':')?;
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) {
        return None;
    }
    Some(time::days_from_civil(year, month, day) * 1440 + hours * 60 + minutes)
}

/// Rothfusz heat index (°C) when temperature >= 27 °C and relative humidity >= 40%.
fn heat_index_c(temp_c: f32, rh: f32) -> Option<f32> {
    if temp_c < 27.0 || rh < 40.0 {
        return None;
    }
    let t = temp_c * 9.0 / 5.0 + 32.0;
    let hi_f = -42.379
        + 2.049_015_3 * t
        + 10.143_331 * rh
        - 0.224_755_4 * t * rh
        - 6.837_83e-3 * t * t
        - 5.481_717e-2 * rh * rh
        + 1.228_74e-3 * t * t * rh
        + 8.528_2e-4 * t * rh * rh
        - 1.99e-6 * t * t * rh * rh;
    Some((hi_f - 32.0) * 5.0 / 9.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(valid: &str, utc: &str, t: &str, rh: &str, ff: &str, msl: &str) -> String {
        format!(
            r#"<tr><td class="valid" style="display:none;" id="valid">{valid}</td>\
<td class="valid_UTC" style="display:none;" id="valid_UTC">{utc}</td>\
<td class="t" style="display:none;" id="t">{t}</td>\
<td class="rh" style="display:none;" id="rh">{rh}</td>\
<td class="ffavg_val" style="display:none;" id="ffavg_val">{ff}</td>\
<td class="msl" style="display:none;" id="msl">{msl}</td></tr>"#
        )
    }

    #[test]
    fn parses_arso_history_last_24_hours_in_order() {
        let html = format!(
            "<table>{}{}{}{}</table>",
            // Newest first, just like ARSO publishes it.
            row("03.12.2026 15:30 CET", "2026-12-03 14:30", "-3.5", "84", "10.0", "1038.5"),
            row("03.12.2026 15:20 CET", "2026-12-03 14:20", "-3.4", "84", "4.0", "1038.4"),
            row("02.12.2026 15:30 CET", "2026-12-02 14:30", "-0.2", "61", "3.6", "1036.0"),
            // Older than 24 hours — should be filtered out.
            row("02.12.2026 15:20 CET", "2026-12-02 14:20", "0.5", "60", "2.0", "1035.5"),
        );

        let history = parse_arso_history(&html).unwrap();
        assert_eq!(history.temperature.len(), 3);
        assert_eq!(history.temperature[0].value, -0.2);
        assert_eq!(history.temperature[0].minutes, 15.0 * 60.0 + 30.0);
        assert_eq!(history.temperature[2].value, -3.5);
        assert_eq!(history.temperature[2].minutes, 24.0 * 60.0 + 15.0 * 60.0 + 30.0);
        // Wind chill only emitted when wind > 4.8 km/h and differs meaningfully from T.
        assert_eq!(history.wind_chill.len(), 1);
        assert!(history.wind_chill[0].value < -6.0);
        assert_eq!(history.pressure.len(), 3);
        assert_eq!(history.humidity.len(), 3);
        // Today's stats only include rows from 03.12.2026 (-3.5 and -3.4), not yesterday (-0.2).
        let today_t = history.today_stat("temperatura").unwrap();
        assert_eq!(today_t.min.as_deref(), Some("-3.5 °C"));
        assert_eq!(today_t.max.as_deref(), Some("-3.4 °C"));
    }

    #[test]
    fn rejects_empty_arso_history() {
        assert!(parse_arso_history("<table><tr><th>header</th></tr></table>").is_err());
    }

    #[test]
    fn computes_three_hour_pressure_trend() {
        let html = format!(
            "<table>{}{}{}</table>",
            row("03.12.2026 18:00 CET", "2026-12-03 17:00", "-3.7", "88", "4.0", "1039.7"),
            row("03.12.2026 15:00 CET", "2026-12-03 14:00", "-3.2", "84", "4.0", "1038.1"),
            row("03.12.2026 12:00 CET", "2026-12-03 11:00", "-2.0", "80", "4.0", "1037.0"),
        );
        let history = parse_arso_history(&html).unwrap();
        let trend = history.pressure_trend_3h().expect("3-hour trend available");
        assert!((trend.delta_hpa - 1.6).abs() < 0.05);
        assert_eq!(trend.arrow(), "↑");
        assert_eq!(trend.label(), "rising fast");
        assert_eq!(trend.summary(), "↑ +1.6 hPa · rising fast (3 h)");

        let steady = PressureTrend { delta_hpa: -0.2 };
        assert_eq!(steady.arrow(), "→");
        assert_eq!(steady.label(), "steady");

        let falling = PressureTrend { delta_hpa: -2.1 };
        assert_eq!(falling.arrow(), "↓");
        assert_eq!(falling.label(), "falling fast");
    }
}
