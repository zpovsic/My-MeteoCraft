//! JNI bridge exposing `meteocraft-core` to the Kotlin/Jetpack Compose Android app.
//! All weather fetching, fallback rules, astronomy, air quality, radar/cloud compositing,
//! RRDtool graph digitization, and alert evaluation run in the shared Rust engine.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use image::imageops::{self, FilterType};
use image::{ImageFormat, Rgba, RgbaImage};
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jstring};
use meteocraft_core::air_quality;
use meteocraft_core::alerts::{self, Alert, Kind};
use meteocraft_core::history::{self, History, Point};
use meteocraft_core::map;
use meteocraft_core::moon::{self, DaylightInfo, MoonPhase};
use meteocraft_core::sky::{self, Extras, Sky, SunTimes, WebcamFeed};
use meteocraft_core::station::{self, Freshness, StationData};
use meteocraft_core::time;
use meteocraft_core::weather_map::{self, Frame, Nearest};
use meteocraft_core::{
    ActiveData, beaufort, conditions, direction_name, english, number, select_active_data,
    temperature_rgb, value_of,
};
use serde::Serialize;

const RADAR_FRAMES: usize = 7;
const OVERHEAD_KM: f32 = 3.0;
const TREND_KM: f32 = 3.0;
const RADAR_STALE: i64 = 40 * 60;

struct EngineState {
    koseze: Option<StationData>,
    koseze_error: Option<String>,
    arso: Option<StationData>,
    sky: Option<Sky>,
    sun: Option<SunTimes>,
    extras: Extras,
    webcams: Vec<WebcamFeed>,
    arso_history: Option<History>,
    air_quality: Option<air_quality::Reading>,
    alerts: alerts::Watch,
    radar_map: Option<RgbaImage>,
    radar_frames: Vec<Frame>,
    radar_layers: HashMap<i64, RgbaImage>,
    radar_rain: HashMap<i64, Option<Nearest>>,
    cloud_layers: HashMap<i64, RgbaImage>,
}

impl Default for EngineState {
    fn default() -> Self {
        Self {
            koseze: None,
            koseze_error: None,
            arso: None,
            sky: None,
            sun: None,
            extras: Extras::default(),
            webcams: Vec::new(),
            arso_history: None,
            air_quality: None,
            alerts: alerts::Watch::new(None),
            radar_map: None,
            radar_frames: Vec::new(),
            radar_layers: HashMap::new(),
            radar_rain: HashMap::new(),
            cloud_layers: HashMap::new(),
        }
    }
}

fn state() -> &'static Mutex<EngineState> {
    static STATE: OnceLock<Mutex<EngineState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(EngineState::default()))
}

// ---------- JSON DTOs ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertRuleDto {
    key: String,
    name: String,
    rule: String,
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InitResponse {
    settings: String,
    rules: Vec<AlertRuleDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FiredAlertDto {
    title: String,
    body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkyDto {
    description: String,
    observed: String,
    night: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NowDto {
    temp_text: String,
    temp_c: Option<f32>,
    temp_rgb: [u8; 3],
    conditions: String,
    feels_like: String,
    dew_point: String,
    today_min: Option<f32>,
    today_avg: Option<f32>,
    today_max: Option<f32>,
    is_arso: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DaylightDto {
    civil_dawn_min: u32,
    sunrise_min: u32,
    solar_noon_min: u32,
    sunset_min: u32,
    civil_dusk_min: u32,
    now_min: u32,
    sunrise: String,
    sunset: String,
    daylight_duration: String,
    status_text: String,
    twilight_summary: String,
    tooltip: String,
    is_daylight: bool,
    is_twilight: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MoonDto {
    angle_deg: f32,
    name: String,
    percent: u8,
    age_days: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SkyEventDto {
    icon: String,
    title: String,
    when: String,
    detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AstronomyDto {
    zodiac_symbol: String,
    zodiac_name: String,
    daylight: DaylightDto,
    moon: MoonDto,
    events: Vec<SkyEventDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WindDto {
    speed_text: String,
    speed_kmh: Option<f32>,
    gust_kmh: Option<f32>,
    beaufort: String,
    compass_point: String,
    direction_deg: Option<f32>,
    direction_name: String,
    is_arso: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PressureDto {
    value: String,
    detail: String,
    trend_summary: Option<String>,
    trend_delta: Option<f32>,
    station_pressure_hpa: Option<f32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HumidityDto {
    value: String,
    percent: Option<f32>,
    detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetricDto {
    title: String,
    value: String,
    detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AirQualityDto {
    label: String,
    rgb: [u8; 3],
    fraction: f32,
    short_detail: String,
    tooltip: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SurfaceTileDto {
    value: String,
    detail: String,
    rgb: [u8; 3],
    fraction: Option<f32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WebcamDto {
    direction: String,
    url: String,
    captured: String,
    hint: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DailyRowDto {
    label: String,
    min: String,
    max: String,
    avg: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordRowDto {
    label: String,
    min_value: String,
    min_when: String,
    max_value: String,
    max_when: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DashboardSnapshot {
    ok: bool,
    error: Option<String>,
    /// `"live"`, `"arso_fallback"`, `"stale"`, or `"offline"`.
    mode: String,
    status_label: String,
    subtitle: String,
    banner: Option<String>,
    sky: Option<SkyDto>,
    now: Option<NowDto>,
    astronomy: AstronomyDto,
    wind: Option<WindDto>,
    pressure: Option<PressureDto>,
    humidity: Option<HumidityDto>,
    rain: Option<MetricDto>,
    snow: Option<MetricDto>,
    air_quality: Option<AirQualityDto>,
    visibility: Option<SurfaceTileDto>,
    ground: Option<SurfaceTileDto>,
    solar: Option<SurfaceTileDto>,
    webcams: Vec<WebcamDto>,
    daily: Vec<DailyRowDto>,
    records_title: String,
    records: Vec<RecordRowDto>,
    fired_alerts: Vec<FiredAlertDto>,
    updated_clock: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PointDto {
    minutes: f64,
    value: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryResponse {
    ok: bool,
    error: Option<String>,
    source: String,
    temperature: Vec<PointDto>,
    wind_chill: Vec<PointDto>,
    heat_index: Vec<PointDto>,
    pressure: Vec<PointDto>,
    humidity: Vec<PointDto>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RadarFrameDto {
    index: usize,
    label: String,
    radar_time: i64,
    clouds_time: i64,
    has_radar: bool,
    has_clouds: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RadarResponse {
    ok: bool,
    error: Option<String>,
    frames: Vec<RadarFrameDto>,
    koseze_x: f32,
    koseze_y: f32,
    nearest_summary: String,
    fired_alerts: Vec<FiredAlertDto>,
}

// ---------- Core Engine Operations ----------

fn build_rules(watch: &alerts::Watch) -> Vec<AlertRuleDto> {
    Kind::ALL
        .into_iter()
        .map(|kind| AlertRuleDto {
            key: kind_key(kind).to_owned(),
            name: kind.name().to_owned(),
            rule: kind.rule(),
            enabled: watch.is_enabled(kind),
        })
        .collect()
}

fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Frost => "frost",
        Kind::Wind => "wind",
        Kind::Rain => "rain",
        Kind::Pressure => "pressure",
        Kind::Nearby => "nearby",
        Kind::AirQuality => "air_quality",
    }
}

fn kind_from_key(key: &str) -> Option<Kind> {
    match key {
        "frost" => Some(Kind::Frost),
        "wind" => Some(Kind::Wind),
        "rain" => Some(Kind::Rain),
        "pressure" => Some(Kind::Pressure),
        "nearby" => Some(Kind::Nearby),
        "air_quality" => Some(Kind::AirQuality),
        _ => None,
    }
}

fn webcam_hint(dir: &str) -> &'static str {
    match dir {
        "N" => "north · Kamnik Alps",
        "NE" => "northeast · Štajerska",
        "E" => "east · Golovec",
        "SE" => "southeast · Dolenjska",
        "S" => "south · Ljubljana Castle & Krim",
        "SW" => "southwest · Ljubljana Marshes",
        "W" => "west · toward Koseze & Rožnik",
        "NW" => "northwest · Šmarna gora & Alps",
        _ => "Ljubljana",
    }
}

fn fetch_dashboard_snapshot() -> DashboardSnapshot {
    // Fetch all 4 sources concurrently in Rust threads.
    let (koseze_res, sky_res, arso_hist_res, aq_res) = std::thread::scope(|s| {
        let h_koseze = s.spawn(station::fetch);
        let h_sky = s.spawn(sky::fetch);
        let h_hist = s.spawn(history::fetch_arso);
        let h_aq = s.spawn(air_quality::fetch);
        (
            h_koseze
                .join()
                .unwrap_or_else(|_| Err(station::FetchError::Http("worker panic".into()))),
            h_sky.join().unwrap_or_else(|_| Err("worker panic".into())),
            h_hist.join().unwrap_or_else(|_| Err("worker panic".into())),
            h_aq.join().unwrap_or_else(|_| Err("worker panic".into())),
        )
    });

    let now_utc = time::now();
    let mut fired_alerts: Vec<FiredAlertDto> = Vec::new();
    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());

    match koseze_res {
        Ok(data) => {
            if data.freshness(now_utc).is_fresh() {
                let cond = alerts::Conditions::of(&data);
                for a in guard.alerts.check(Instant::now(), &cond) {
                    fired_alerts.push(alert_dto(a));
                }
            }
            guard.koseze = Some(data);
            guard.koseze_error = None;
        }
        Err(e) => {
            guard.koseze_error = Some(e.to_string());
        }
    }

    if let Ok(obs) = sky_res {
        if let Some(sky) = obs.sky {
            guard.sky = Some(sky);
        }
        if let Some(st) = obs.station {
            guard.arso = Some(st);
        }
        if let Some(sun) = obs.sun {
            guard.sun = Some(sun);
        }
        if obs.extras.has_any() || obs.extras.station_pressure_hpa.is_some() {
            guard.extras = obs.extras;
        }
        if !obs.webcams.is_empty() {
            guard.webcams = obs.webcams;
        }
    }

    if let Ok(hist) = arso_hist_res {
        guard.arso_history = Some(hist);
    }

    if let Ok(aq) = aq_res {
        if let Some(a) = guard.alerts.check_air_quality(&aq) {
            fired_alerts.push(alert_dto(a));
        }
        guard.air_quality = Some(aq);
    }

    build_snapshot(&guard, now_utc, fired_alerts)
}

fn alert_dto(a: Alert) -> FiredAlertDto {
    FiredAlertDto {
        title: a.title,
        body: a.body,
    }
}

fn build_snapshot(
    st: &EngineState,
    now_utc: i64,
    fired_alerts: Vec<FiredAlertDto>,
) -> DashboardSnapshot {
    let daylight = DaylightInfo::at(now_utc, st.sun);
    let moon_phase = MoonPhase::at(now_utc);
    let (zodiac_symbol, zodiac_name) = moon::zodiac_sign(now_utc);
    let events: Vec<SkyEventDto> = moon::upcoming_events(now_utc)
        .into_iter()
        .take(3)
        .map(|e| SkyEventDto {
            icon: e.icon.to_owned(),
            title: e.title,
            when: e.when,
            detail: e.detail,
        })
        .collect();

    let astronomy = AstronomyDto {
        zodiac_symbol: zodiac_symbol.to_owned(),
        zodiac_name: zodiac_name.to_owned(),
        daylight: DaylightDto {
            civil_dawn_min: daylight.civil_dawn_min,
            sunrise_min: daylight.sunrise_min,
            solar_noon_min: daylight.solar_noon_min,
            sunset_min: daylight.sunset_min,
            civil_dusk_min: daylight.civil_dusk_min,
            now_min: daylight.now_min,
            sunrise: daylight.sunrise(),
            sunset: daylight.sunset(),
            daylight_duration: daylight.daylight_duration(),
            status_text: daylight.status_text(),
            twilight_summary: daylight.twilight_summary(),
            tooltip: daylight.tooltip(),
            is_daylight: daylight.is_daylight(),
            is_twilight: daylight.is_twilight(),
        },
        moon: MoonDto {
            angle_deg: moon_phase.angle_deg as f32,
            name: moon_phase.name().to_owned(),
            percent: moon_phase.percent(),
            age_days: moon_phase.age_days as f32,
        },
        events,
    };

    let sky = st.sky.as_ref().map(|s| SkyDto {
        description: s.description.clone(),
        observed: s.observed.clone(),
        night: s.night,
    });

    let active = select_active_data(
        st.koseze.as_ref(),
        st.arso.as_ref(),
        st.koseze_error.is_some(),
        now_utc,
    );

    let (mode, status_label, subtitle, banner, data, koseze_backup, is_arso) = match active {
        Some(ActiveData::Koseze(d)) => {
            let banner = st
                .koseze_error
                .as_ref()
                .map(|err| format!("Showing the last data received. {err}"));
            let sub = format!("Measured {}", d.last_measurement.replace(" ob ", " at "));
            ("live", "Live", sub, banner, Some(d), None, false)
        }
        Some(ActiveData::ArsoFallback { arso, koseze }) => {
            let arso_when = arso.last_measurement.replace(" ob ", " at ");
            let (sub, banner) = match koseze {
                Some(k) => match k.freshness(now_utc) {
                    Freshness::Stale(age) => (
                        format!(
                            "Showing ARSO · Ljubljana Bežigrad ({arso_when}) · Koseze last updated {}",
                            time::format_age(age)
                        ),
                        format!(
                            "Koseze station data is outdated (last measurement {}, {}). Showing live data from ARSO Ljubljana Bežigrad ({arso_when}) instead.",
                            k.last_measurement.replace(" ob ", " at "),
                            time::format_age(age),
                        ),
                    ),
                    _ => (
                        format!("Showing ARSO · Ljubljana Bežigrad ({arso_when})"),
                        format!(
                            "Koseze station data age is unknown. Showing live data from ARSO Ljubljana Bežigrad ({arso_when}) instead."
                        ),
                    ),
                },
                None => (
                    format!("Showing ARSO · Ljubljana Bežigrad ({arso_when}) · Koseze unreachable"),
                    format!(
                        "Koseze station is unreachable. Showing live data from ARSO Ljubljana Bežigrad ({arso_when}) instead."
                    ),
                ),
            };
            (
                "arso_fallback",
                "ARSO fallback",
                sub,
                Some(banner),
                Some(arso),
                koseze,
                true,
            )
        }
        Some(ActiveData::StaleKoseze(d, freshness)) => {
            let sub = format!("Measured {}", d.last_measurement.replace(" ob ", " at "));
            let banner = match freshness {
                Freshness::Stale(age) => format!(
                    "No fresh data from the station — last measurement was {} ({}). The readings below are outdated.",
                    d.last_measurement.replace(" ob ", " at "),
                    time::format_age(age),
                ),
                _ => "Could not tell how fresh the station data is.".to_owned(),
            };
            ("stale", "Stale", sub, Some(banner), Some(d), None, false)
        }
        None => (
            "offline",
            "Offline",
            st.koseze_error
                .clone()
                .unwrap_or_else(|| "Unable to reach weather stations".to_owned()),
            st.koseze_error.clone(),
            None,
            None,
            false,
        ),
    };

    let arso_today = if is_arso {
        st.arso_history.as_ref()
    } else {
        None
    };
    let pressure_trend = st
        .arso_history
        .as_ref()
        .and_then(History::pressure_trend_3h);

    let now = data.map(|d| {
        let temp_text = value_of(d.reading("temperatura")).to_owned();
        let temp_c = number(&temp_text);
        let temp_rgb = temp_c.map_or([229, 234, 242], temperature_rgb);
        let stat = d
            .daily_stat("temperatura")
            .or_else(|| arso_today.and_then(|h| h.today_stat("temperatura")));
        let mut today_min = stat.and_then(|s| s.min.as_deref()).and_then(number);
        let mut today_max = stat.and_then(|s| s.max.as_deref()).and_then(number);
        let today_avg = stat.and_then(|s| s.avg.as_deref()).and_then(number);
        if let (Some(cur), Some(mn), Some(mx)) = (temp_c, today_min, today_max) {
            today_min = Some(mn.min(cur));
            today_max = Some(mx.max(cur));
        }
        NowDto {
            temp_text,
            temp_c,
            temp_rgb,
            conditions: conditions(d),
            feels_like: value_of(d.reading("občutek mraza")).to_owned(),
            dew_point: value_of(d.reading("rosišče")).to_owned(),
            today_min,
            today_avg,
            today_max,
            is_arso,
        }
    });

    let wind = data.map(|d| {
        let compass_point = d
            .wind
            .direction
            .split_whitespace()
            .next()
            .unwrap_or("—")
            .to_owned();
        let kmh = d.wind.speed_kmh;
        WindDto {
            speed_text: match kmh {
                Some(v) => format!("{v:.1} km/h"),
                None => d.wind.speed.clone(),
            },
            speed_kmh: kmh,
            gust_kmh: d.wind.gust_kmh,
            beaufort: kmh.map_or_else(String::new, |v| beaufort(v).to_owned()),
            direction_name: direction_name(&compass_point).to_owned(),
            compass_point,
            direction_deg: d.wind.direction_deg,
            is_arso,
        }
    });

    let pressure = data.map(|d| {
        let detail = d
            .daily_stat("tlak")
            .or_else(|| arso_today.and_then(|h| h.today_stat("tlak")))
            .and_then(|s| Some(format!("today {} – {}", s.min.as_deref()?, s.max.as_deref()?)))
            .unwrap_or_else(|| {
                if is_arso {
                    "ARSO Bežigrad · sea level".to_owned()
                } else {
                    String::new()
                }
            });
        PressureDto {
            value: value_of(d.reading("zračni tlak")).to_owned(),
            detail,
            trend_summary: pressure_trend.map(|t| t.summary()),
            trend_delta: pressure_trend.map(|t| t.delta_hpa),
            station_pressure_hpa: st.extras.station_pressure_hpa,
        }
    });

    let humidity = data.map(|d| {
        let value = value_of(d.reading("vlažnost")).to_owned();
        let detail = d
            .daily_stat("vlaga")
            .or_else(|| arso_today.and_then(|h| h.today_stat("vlaga")))
            .and_then(|s| Some(format!("today {} – {}", s.min.as_deref()?, s.max.as_deref()?)))
            .unwrap_or_else(|| {
                if is_arso {
                    "ARSO Bežigrad".to_owned()
                } else {
                    String::new()
                }
            });
        HumidityDto {
            percent: number(&value),
            value,
            detail,
        }
    });

    let rain = data.map(|d| {
        let (title, recent) = if let Some(r) = d.precipitation("padavine v zadnji uri") {
            ("Rain, last hour", r.value.as_str())
        } else if let Some(r) = d.precipitation("padavine v 10 min") {
            ("Rain, last 10 min", r.value.as_str())
        } else {
            ("Rain, last hour", "—")
        };
        let detail = if let Some(r) = d.precipitation("padavine zadnjih 24h") {
            format!("last 24 h: {}", r.value)
        } else if let Some(r) = d.precipitation("padavine zadnjih 12h") {
            format!("last 12 h: {}", r.value)
        } else {
            "last 24 h: —".to_owned()
        };
        MetricDto {
            title: title.to_owned(),
            value: recent.to_owned(),
            detail,
        }
    });

    let snow = data.map(|d| {
        let value = value_of(d.precipitation("višina snežne odeje")).to_owned();
        let detail = match number(&value) {
            Some(cm) if cm > 0.0 => "snow cover",
            Some(_) => "no snow",
            None => "no snow reported",
        };
        MetricDto {
            title: "Snow depth".to_owned(),
            value,
            detail: detail.to_owned(),
        }
    });

    let air_quality = st.air_quality.as_ref().and_then(|r| {
        let idx = r.index()?;
        Some(AirQualityDto {
            label: idx.label().to_owned(),
            rgb: idx.rgb(),
            fraction: idx.fraction(),
            short_detail: r.short_detail(),
            tooltip: r.tooltip(),
        })
    });

    let visibility = st.extras.visibility_km.map(|km| {
        let value = if km < 10.0 {
            format!("{km:.1} km")
        } else {
            format!("{km:.0} km")
        };
        let (detail, rgb) = if km < 1.0 {
            ("fog", [248, 113, 113])
        } else if km < 2.0 {
            ("dense mist", [251, 146, 60])
        } else if km < 5.0 {
            ("mist / haze", [251, 146, 60])
        } else if km < 10.0 {
            ("moderate", [77, 163, 255])
        } else if km < 20.0 {
            ("good", [52, 211, 153])
        } else {
            ("very clear", [52, 211, 153])
        };
        SurfaceTileDto {
            value,
            detail: detail.to_owned(),
            rgb,
            fraction: None,
        }
    });

    let ground = st.extras.ground_temp_c.map(|t| {
        let status = if t <= 0.0 {
            "ground frost"
        } else if t <= 2.0 {
            "near freezing"
        } else {
            "above freezing"
        };
        let detail = match st.extras.soil_temp_c {
            Some(soil) => format!("{status} · soil 5 cm: {soil:.1} °C"),
            None => status.to_owned(),
        };
        SurfaceTileDto {
            value: format!("{t:.1} °C"),
            detail,
            rgb: temperature_rgb(t),
            fraction: None,
        }
    });

    let solar = st.extras.solar_rad_wm2.map(|w| {
        let desc = if w < 10.0 {
            "dark / twilight"
        } else if w < 100.0 {
            "weak sun"
        } else if w < 300.0 {
            "moderate sun"
        } else if w < 600.0 {
            "strong sun"
        } else {
            "intense sun"
        };
        let detail = match st.extras.diffuse_rad_wm2 {
            Some(d) if w >= 10.0 => format!("{desc} · diffuse {d:.0} W/m²"),
            _ => desc.to_owned(),
        };
        SurfaceTileDto {
            value: format!("{w:.0} W/m²"),
            detail,
            rgb: [251, 146, 60],
            fraction: Some((w / 1000.0).clamp(0.0, 1.0)),
        }
    });

    let webcams: Vec<WebcamDto> = st
        .webcams
        .iter()
        .map(|w| WebcamDto {
            direction: w.direction.clone(),
            url: w.url.clone(),
            captured: w.captured.clone(),
            hint: webcam_hint(&w.direction).to_owned(),
        })
        .collect();

    let daily: Vec<DailyRowDto> = data
        .map(|d| {
            d.daily
                .iter()
                .map(|row| DailyRowDto {
                    label: english(&row.label).to_owned(),
                    min: row.min.clone().unwrap_or_else(|| "—".to_owned()),
                    max: row.max.clone().unwrap_or_else(|| "—".to_owned()),
                    avg: row.avg.clone().unwrap_or_else(|| "—".to_owned()),
                })
                .collect()
        })
        .unwrap_or_default();

    let (records_title, records_source) = match data {
        Some(d) if !d.records.is_empty() => ("All-time records", Some(d)),
        _ => match koseze_backup.filter(|k| !k.records.is_empty()) {
            Some(k) => ("All-time records (Koseze)", Some(k)),
            None => ("All-time records", None),
        },
    };
    let records: Vec<RecordRowDto> = records_source
        .map(|d| {
            d.records
                .iter()
                .map(|r| RecordRowDto {
                    label: english(&r.label).to_owned(),
                    min_value: r
                        .min
                        .as_ref()
                        .map_or_else(|| "—".to_owned(), |e| e.value.clone()),
                    min_when: r
                        .min
                        .as_ref()
                        .map_or_else(String::new, |e| e.when.clone()),
                    max_value: r
                        .max
                        .as_ref()
                        .map_or_else(|| "—".to_owned(), |e| e.value.clone()),
                    max_when: r
                        .max
                        .as_ref()
                        .map_or_else(String::new, |e| e.when.clone()),
                })
                .collect()
        })
        .unwrap_or_default();

    DashboardSnapshot {
        ok: data.is_some(),
        error: if data.is_none() {
            st.koseze_error.clone()
        } else {
            None
        },
        mode: mode.to_owned(),
        status_label: status_label.to_owned(),
        subtitle,
        banner,
        sky,
        now,
        astronomy,
        wind,
        pressure,
        humidity,
        rain,
        snow,
        air_quality,
        visibility,
        ground,
        solar,
        webcams,
        daily,
        records_title: records_title.to_owned(),
        records,
        fired_alerts,
        updated_clock: time::ljubljana_clock(now_utc),
    }
}

fn points_dto(pts: &[Point]) -> Vec<PointDto> {
    pts.iter()
        .map(|p| PointDto {
            minutes: p.minutes,
            value: p.value,
        })
        .collect()
}

fn fetch_history(use_arso: bool) -> HistoryResponse {
    if !use_arso && let Ok(h) = history::fetch() {
        return HistoryResponse {
            ok: true,
            error: None,
            source: "Ljubljana Koseze".to_owned(),
            temperature: points_dto(&h.temperature),
            wind_chill: points_dto(&h.wind_chill),
            heat_index: points_dto(&h.heat_index),
            pressure: points_dto(&h.pressure),
            humidity: points_dto(&h.humidity),
        };
    }

    let cached = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.arso_history.clone()
    };
    let res = match cached {
        Some(h) => Ok(h),
        None => history::fetch_arso(),
    };
    match res {
        Ok(h) => HistoryResponse {
            ok: true,
            error: None,
            source: "ARSO Ljubljana Bežigrad".to_owned(),
            temperature: points_dto(&h.temperature),
            wind_chill: points_dto(&h.wind_chill),
            heat_index: points_dto(&h.heat_index),
            pressure: points_dto(&h.pressure),
            humidity: points_dto(&h.humidity),
        },
        Err(e) => HistoryResponse {
            ok: false,
            error: Some(e),
            source: String::new(),
            temperature: Vec::new(),
            wind_chill: Vec::new(),
            heat_index: Vec::new(),
            pressure: Vec::new(),
            humidity: Vec::new(),
        },
    }
}

fn fetch_radar() -> RadarResponse {
    let (have_map, have_radar, have_clouds) = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        (
            guard.radar_map.is_some(),
            guard.radar_layers.keys().copied().collect::<Vec<_>>(),
            guard.cloud_layers.keys().copied().collect::<Vec<_>>(),
        )
    };

    let update = weather_map::fetch(RADAR_FRAMES, have_map, &have_radar, &have_clouds);

    let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = update.map {
        guard.radar_map = Some(m);
    }
    for (t, img, nearest) in update.radar {
        guard.radar_layers.insert(t, img);
        guard.radar_rain.insert(t, nearest);
    }
    for (t, img) in update.clouds {
        guard.cloud_layers.insert(t, img);
    }
    if !update.frames.is_empty() {
        guard.radar_frames = update.frames;
        let frames = guard.radar_frames.clone();
        guard
            .radar_layers
            .retain(|t, _| frames.iter().any(|f| f.radar == *t));
        guard
            .radar_rain
            .retain(|t, _| frames.iter().any(|f| f.radar == *t));
        guard
            .cloud_layers
            .retain(|t, _| frames.iter().any(|f| f.clouds == *t));
    }

    let shown: Vec<Frame> = {
        let with_radar: Vec<Frame> = guard
            .radar_frames
            .iter()
            .filter(|f| guard.radar_layers.contains_key(&f.radar))
            .copied()
            .collect();
        if !with_radar.is_empty() {
            with_radar
        } else {
            guard
                .radar_frames
                .iter()
                .filter(|f| guard.cloud_layers.contains_key(&f.clouds))
                .copied()
                .collect()
        }
    };

    let nearby = compute_nearby_rain(&guard, &shown);
    let mut fired_alerts = Vec::new();
    if let Some(a) = guard.alerts.check_radar(nearby) {
        fired_alerts.push(alert_dto(a));
    }

    let nearest_summary = match nearby {
        Some(n) if n.overhead => "Rain or snow over Koseze".to_owned(),
        Some(n) => format!(
            "Rain or snow {:.0} km to the {}{}",
            n.km,
            n.from,
            if n.closer { " · getting closer" } else { "" }
        ),
        None if shown
            .last()
            .is_some_and(|f| guard.radar_layers.contains_key(&f.radar)) =>
        {
            format!(
                "No rain or snow within {:.0} km",
                weather_map::RAIN_RANGE_KM
            )
        }
        None => "Satellite clouds only (radar unavailable)".to_owned(),
    };

    let frames: Vec<RadarFrameDto> = shown
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let has_radar = guard.radar_layers.contains_key(&f.radar);
            let has_clouds = guard.cloud_layers.contains_key(&f.clouds);
            let mut parts = Vec::new();
            if has_radar {
                parts.push(format!("radar {}", weather_map::ljubljana_clock(f.radar)));
            }
            if has_clouds {
                parts.push(format!("clouds {}", weather_map::ljubljana_clock(f.clouds)));
            }
            RadarFrameDto {
                index,
                label: parts.join(" · "),
                radar_time: f.radar,
                clouds_time: f.clouds,
                has_radar,
                has_clouds,
            }
        })
        .collect();

    let [kx, ky] = weather_map::koseze();
    RadarResponse {
        ok: !frames.is_empty() || guard.radar_map.is_some(),
        error: update.problem,
        frames,
        koseze_x: kx,
        koseze_y: ky,
        nearest_summary,
        fired_alerts,
    }
}

fn compute_nearby_rain(st: &EngineState, shown: &[Frame]) -> Option<alerts::Nearby> {
    let newest = shown.last()?;
    if time::now() - newest.radar > RADAR_STALE {
        return None;
    }
    let nearest = (*st.radar_rain.get(&newest.radar)?)?;
    let half_hour_ago = newest.radar - 30 * 60;
    let earlier = st
        .radar_rain
        .iter()
        .filter(|(t, _)| **t <= half_hour_ago)
        .max_by_key(|(t, _)| **t)
        .and_then(|(_, &n)| n);
    let closer = earlier.is_some_and(|was| was.km - nearest.km >= TREND_KM);
    Some(alerts::Nearby {
        km: nearest.km,
        from: weather_map::compass_name(nearest.bearing),
        closer,
        overhead: nearest.km <= OVERHEAD_KM,
    })
}

fn render_radar_frame_png(frame_index: usize, show_clouds: bool, show_radar: bool) -> Vec<u8> {
    let guard = state().lock().unwrap_or_else(|e| e.into_inner());
    let [w, h] = weather_map::SIZE;
    let mut canvas = match &guard.radar_map {
        Some(base) => imageops::resize(base, w, h, FilterType::Triangle),
        None => RgbaImage::from_pixel(w, h, Rgba([13, 18, 29, 255])),
    };

    let shown: Vec<Frame> = {
        let with_radar: Vec<Frame> = guard
            .radar_frames
            .iter()
            .filter(|f| guard.radar_layers.contains_key(&f.radar))
            .copied()
            .collect();
        if !with_radar.is_empty() {
            with_radar
        } else {
            guard
                .radar_frames
                .iter()
                .filter(|f| guard.cloud_layers.contains_key(&f.clouds))
                .copied()
                .collect()
        }
    };

    if let Some(frame) = shown.get(frame_index).or_else(|| shown.last()) {
        if show_clouds && let Some(clouds) = guard.cloud_layers.get(&frame.clouds) {
            let scaled = imageops::resize(clouds, w, h, FilterType::Triangle);
            imageops::overlay(&mut canvas, &scaled, 0, 0);
        }
        if show_radar && let Some(radar) = guard.radar_layers.get(&frame.radar) {
            imageops::overlay(&mut canvas, radar, 0, 0);
        }
    }

    let [kx, ky] = weather_map::koseze();
    draw_marker(&mut canvas, kx * w as f32, ky * h as f32);
    encode_png(&canvas)
}

fn draw_marker(img: &mut RgbaImage, cx: f32, cy: f32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let min_x = (cx - 16.0).floor().max(0.0) as i32;
    let max_x = (cx + 16.0).ceil().min((w - 1) as f32) as i32;
    let min_y = (cy - 16.0).floor().max(0.0) as i32;
    let max_y = (cy + 16.0).ceil().min((h - 1) as f32) as i32;
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let overlay = if d <= 5.0 {
                Some([77u8, 163, 255, 255])
            } else if d <= 7.0 {
                Some([255, 255, 255, 255])
            } else if d <= 14.0 {
                Some([77, 163, 255, 55])
            } else {
                None
            };
            if let Some([sr, sg, sb, sa]) = overlay {
                let px = img.get_pixel_mut(x as u32, y as u32);
                let a = f32::from(sa) / 255.0;
                for i in 0..3 {
                    let dst = f32::from(px.0[i]);
                    let src = f32::from([sr, sg, sb][i]);
                    px.0[i] = (src * a + dst * (1.0 - a)).round() as u8;
                }
                px.0[3] = 255;
            }
        }
    }
}

fn encode_png(img: &RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png);
    out
}

fn return_jstring(env: &mut JNIEnv<'_>, text: &str) -> jstring {
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn return_bytes(env: &mut JNIEnv<'_>, bytes: &[u8]) -> jbyteArray {
    env.byte_array_from_slice(bytes)
        .map(|a| a.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_jstring(env: &mut JNIEnv<'_>, s: JString<'_>) -> String {
    env.get_string(&s)
        .map(|js| js.to_string_lossy().into_owned())
        .unwrap_or_default()
}

// ---------- JNI Entry Points ----------

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeInit<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    cache_dir: JString<'local>,
    alert_settings: JString<'local>,
) -> jstring {
    let dir = read_jstring(&mut env, cache_dir);
    if !dir.is_empty() {
        map::set_cache_dir(PathBuf::from(dir));
    }
    let raw_settings = read_jstring(&mut env, alert_settings);
    let saved = if raw_settings == "__default__" {
        None
    } else {
        Some(raw_settings.as_str())
    };
    let resp = {
        let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.alerts = alerts::Watch::new(saved);
        InitResponse {
            settings: guard.alerts.settings(),
            rules: build_rules(&guard.alerts),
        }
    };
    let json = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_owned());
    return_jstring(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeFetchDashboard<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    let snapshot = fetch_dashboard_snapshot();
    let json = serde_json::to_string(&snapshot).unwrap_or_else(|_| r#"{"ok":false}"#.to_owned());
    return_jstring(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeRenderSkyIconPng<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    size_px: jint,
) -> jbyteArray {
    let size = (size_px.clamp(32, 256)) as usize;
    let sky = {
        let guard = state().lock().unwrap_or_else(|e| e.into_inner());
        guard.sky.clone()
    };
    let Some(sky) = sky else {
        return return_bytes(&mut env, &[]);
    };
    let rgba = sky::icon::render(&sky, size, 3.0);
    let Some(img) = RgbaImage::from_raw(size as u32, size as u32, rgba) else {
        return return_bytes(&mut env, &[]);
    };
    let png = encode_png(&img);
    return_bytes(&mut env, &png)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeFetchHistoryJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    use_arso: jboolean,
) -> jstring {
    let resp = fetch_history(use_arso != 0);
    let json = serde_json::to_string(&resp).unwrap_or_else(|_| r#"{"ok":false}"#.to_owned());
    return_jstring(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeFetchRadarJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    let resp = fetch_radar();
    let json = serde_json::to_string(&resp).unwrap_or_else(|_| r#"{"ok":false}"#.to_owned());
    return_jstring(&mut env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeRenderRadarFramePng<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    frame_index: jint,
    show_clouds: jboolean,
    show_radar: jboolean,
) -> jbyteArray {
    let png = render_radar_frame_png(
        frame_index.max(0) as usize,
        show_clouds != 0,
        show_radar != 0,
    );
    return_bytes(&mut env, &png)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeFetchKosezeMapPng<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jbyteArray {
    let Ok(mut loaded) = map::load() else {
        return return_bytes(&mut env, &[]);
    };
    let (cx, cy) = (loaded.image.width() as f32 * 0.5, loaded.image.height() as f32 * 0.5);
    draw_marker(&mut loaded.image, cx, cy);
    let png = encode_png(&loaded.image);
    return_bytes(&mut env, &png)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeFetchWebcamBytes<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    url: JString<'local>,
) -> jbyteArray {
    let url = read_jstring(&mut env, url);
    if url.is_empty() {
        return return_bytes(&mut env, &[]);
    }
    let bytes = ureq::get(&url)
        .header(
            "User-Agent",
            concat!("meteocraft/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .and_then(|mut r| r.body_mut().read_to_vec())
        .unwrap_or_default();
    return_bytes(&mut env, &bytes)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_meteocraft_app_bridge_MeteoBridge_nativeSetAlertEnabled<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    key: JString<'local>,
    enabled: jboolean,
) -> jstring {
    let key = read_jstring(&mut env, key);
    let settings = {
        let mut guard = state().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kind) = kind_from_key(&key) {
            guard.alerts.set_enabled(kind, enabled != 0);
        }
        guard.alerts.settings()
    };
    return_jstring(&mut env, &settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_snapshot_json_cleanly() {
        let state = EngineState::default();
        let snap = build_snapshot(&state, 1_796_320_000, Vec::new());
        let json = serde_json::to_string(&snap).unwrap();
        assert!(json.contains("\"astronomy\""));
        assert!(json.contains("\"daylight\""));
        assert!(json.contains("\"moon\""));
    }
}
