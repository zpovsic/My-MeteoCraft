#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod air_quality;
mod alerts;
mod app_window;
mod charts;
mod history;
mod map;
mod moon;
#[cfg(windows)]
mod notify;
mod sky;
mod station;
mod theme;
mod time;
#[cfg(windows)]
mod tray;
mod weather_map;
mod webcam;
mod widgets;

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2, ViewportCommand,
};

use sky::Sky;
use station::{FetchError, Freshness, StationData};
use widgets::{CardFn, caption, card_title, muted};

/// The station page itself refreshes every 5 minutes.
const REFRESH_INTERVAL: Duration = Duration::from_secs(300);
/// Until the first download succeeds (e.g. the network isn't up yet right after sign-in).
const RETRY_INTERVAL: Duration = Duration::from_secs(30);
/// The weather symbol in the header, in points, and the resolution it is drawn at.
const SKY_ICON_SIZE: f32 = 54.0;
const SKY_ICON_PIXELS: usize = 160;
/// Keys of the settings eframe saves between runs.
const ALERTS_KEY: &str = "alerts";
const CHARTS_PLACEMENT_KEY: &str = "charts-window";
const WEATHER_PLACEMENT_KEY: &str = "weather-window";
const WEBCAM_PLACEMENT_KEY: &str = "webcam-window";
/// The map is twice as wide as it is tall, with the controls below it.
const WEATHER_WINDOW_SIZE: Vec2 = egui::vec2(1100.0, 760.0);
/// Full 4:3 webcam photo (800×600) with compass controls below it.
const WEBCAM_WINDOW_SIZE: Vec2 = egui::vec2(860.0, 720.0);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MeteoCraft – Ljubljana Koseze")
            .with_inner_size([1000.0, 750.0])
            .with_min_inner_size([460.0, 440.0]),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "MeteoCraft",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(MeteoApp::new(cc.egui_ctx.clone(), cc.storage)))
        }),
    )
}

/// On Windows wgpu would otherwise pick Vulkan on NVIDIA cards, whose driver kept
/// tens of GB of GPU memory committed to the process after a few hours.
/// `WGPU_BACKEND` still overrides this.
#[cfg(windows)]
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends =
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12);
    WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

#[cfg(not(windows))]
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    Default::default()
}

struct MeteoApp {
    ctx: egui::Context,
    data: Option<StationData>,
    /// Live readings from ARSO Ljubljana Bežigrad, used when Koseze is unavailable or stale.
    arso: Option<StationData>,
    error: Option<String>,
    pending: Option<Receiver<Result<StationData, FetchError>>>,
    last_fetch: Instant,
    map: Map,
    sky: Option<(Sky, egui::TextureHandle)>,
    /// Today's sunrise and sunset for Ljubljana from ARSO.
    sun: Option<sky::SunTimes>,
    /// Extra surface readings from ARSO Ljubljana Bežigrad (visibility, 5 cm ground temp, solar).
    extras: sky::Extras,
    sky_pending: Option<Receiver<Result<sky::Observation, String>>>,
    /// When the last successful ARSO observation was requested.
    sky_fetched: Option<Instant>,
    /// Hourly air quality from ARSO Ljubljana (PM2.5, PM10, NO₂, O₃, CO).
    air_quality: Option<air_quality::Reading>,
    air_quality_pending: Option<Receiver<Result<air_quality::Reading, String>>>,
    air_quality_fetched: Option<Instant>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    /// Set when the user picks Quit, so closing the window really exits.
    quitting: bool,
    /// Launched at sign-in: hide the window on the first frame and live in the tray.
    start_in_tray: bool,
    /// The window with the last 24 hours as charts, while it is open.
    charts: Option<ChartsWindow>,
    /// Where the charts window was last, to open it there again.
    charts_placement: Option<Placement>,
    /// Last 24 hours from ARSO Ljubljana Bežigrad (3-hour pressure trend and fallback charts).
    arso_history: ArsoHistory,
    /// Clouds and rain around Slovenia, on a card and in a window of their own.
    weather: weather_map::WeatherMap,
    /// Set while the clouds and radar window is open.
    weather_window: Option<Opening>,
    weather_placement: Option<Placement>,
    /// Live 360° rooftop sky camera from ARSO Ljubljana Bežigrad.
    webcam: webcam::Webcam,
    /// Set while the full-size live sky cam window is open.
    webcam_window: Option<Opening>,
    webcam_placement: Option<Placement>,
    alerts: alerts::Watch,
    /// Sent when a notification is clicked, from whichever thread Windows reports it on.
    alert_clicks: (Sender<()>, Receiver<()>),
}

/// Which station's readings are currently shown on the dashboard and tray.
enum ActiveData<'a> {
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

fn select_active_data<'a>(
    data: Option<&'a StationData>,
    arso: Option<&'a StationData>,
    has_error: bool,
    now: i64,
) -> Option<ActiveData<'a>> {
    let fresh_arso = || {
        arso.filter(|a| a.freshness_within(now, sky::STALE_AFTER).is_fresh())
    };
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

/// A window's position and inner size, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    position: Pos2,
    size: Vec2,
}

impl Placement {
    fn parse(text: &str) -> Option<Self> {
        let values: Vec<f32> = text
            .split(',')
            .map(|v| v.trim().parse().ok())
            .collect::<Option<_>>()?;
        let [x, y, width, height] = values[..] else {
            return None;
        };
        Some(Self {
            position: Pos2::new(x, y),
            size: Vec2::new(width, height),
        })
    }

    fn to_text(self) -> String {
        format!(
            "{},{},{},{}",
            self.position.x, self.position.y, self.size.x, self.size.y
        )
    }

    /// Whether the top of the window, where it can be dragged, is on a monitor. A saved
    /// position may be on a monitor that has since been disconnected.
    #[cfg(windows)]
    fn is_on_screen(&self, pixels_per_point: f32) -> bool {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
        let point = POINT {
            x: ((self.position.x + self.size.x / 2.0) * pixels_per_point) as i32,
            y: ((self.position.y + 10.0) * pixels_per_point) as i32,
        };
        !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_null()
    }

    #[cfg(not(windows))]
    fn is_on_screen(&self, _pixels_per_point: f32) -> bool {
        true
    }
}

/// Where one of the app's other windows opens.
#[derive(Debug, Clone, Copy)]
struct Opening {
    size: Vec2,
    position: Option<Pos2>,
}

impl Opening {
    /// Leaves room for the title bar and the taskbar.
    const SCREEN_MARGIN: f32 = 140.0;

    /// Where the window was last if that is still on screen, otherwise centered at `size`
    /// or as much of it as fits.
    fn new(last: Option<Placement>, size: Vec2, ctx: &egui::Context) -> Self {
        match last {
            Some(last) if last.is_on_screen(ctx.pixels_per_point()) => Self {
                size: last.size,
                position: Some(last.position),
            },
            _ => {
                let monitor = ctx.input(|i| i.viewport().monitor_size);
                let size = match monitor {
                    Some(monitor) => size.min(monitor - Vec2::splat(Self::SCREEN_MARGIN)),
                    None => size,
                };
                Self {
                    size,
                    position: monitor.map(|monitor| ((monitor - size) / 2.0).max(Vec2::ZERO).to_pos2()),
                }
            }
        }
    }

    /// Shows the window for this frame. Returns whether it was asked to close, and where
    /// it is if that is worth reopening at.
    fn show(
        self,
        ctx: &egui::Context,
        id: egui::ViewportId,
        title: &str,
        min_size: Vec2,
        mut add_contents: impl FnMut(&mut egui::Ui),
    ) -> (bool, Option<Placement>) {
        let mut builder = egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(self.size)
            .with_min_inner_size(min_size);
        if let Some(position) = self.position {
            builder = builder.with_position(position);
        }
        ctx.show_viewport_immediate(id, builder, |ui, _| {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG)
                        .inner_margin(Margin::symmetric(24, 18)),
                )
                .show(ui, &mut add_contents);
            ui.input(|i| {
                let viewport = i.viewport();
                // A minimized or maximized window has no position worth reopening at.
                let normal = viewport.minimized != Some(true) && viewport.maximized != Some(true);
                let placement = viewport
                    .outer_rect
                    .zip(viewport.inner_rect)
                    .filter(|_| normal)
                    .map(|(outer, inner)| Placement {
                        position: outer.min,
                        size: inner.size(),
                    });
                (viewport.close_requested(), placement)
            })
        })
    }
}

struct ChartsWindow {
    history: Option<history::History>,
    error: Option<String>,
    pending: Option<Receiver<Result<history::History, String>>>,
    opening: Opening,
}

impl ChartsWindow {
    /// Tall enough to show all the charts without scrolling.
    const SIZE: Vec2 = egui::vec2(1060.0, 1060.0);

    fn new(last: Option<Placement>, ctx: &egui::Context) -> Self {
        Self {
            history: None,
            error: None,
            pending: None,
            opening: Opening::new(last, Self::SIZE, ctx),
        }
    }

    fn viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("charts")
    }

    /// Set for a frame by a click on one of the station's graphs.
    fn request_id() -> egui::Id {
        egui::Id::unique("open-charts")
    }

    fn load(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(history::fetch());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("download thread stopped unexpectedly".into()),
        };
        self.pending = None;
        match result {
            Ok(history) => {
                self.history = Some(history);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn ui(&self, ui: &mut egui::Ui, source: &ChartsSource<'_>) {
        let (loading, history, error) = match source {
            ChartsSource::Koseze(_) => (
                self.pending.is_some(),
                self.history.as_ref(),
                self.error.as_deref(),
            ),
            ChartsSource::Arso { history, .. } => (
                history.pending.is_some(),
                history.history.as_ref(),
                history.error.as_deref(),
            ),
        };
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Last 24 hours")
                    .size(24.0)
                    .strong()
                    .color(theme::TEXT),
            );
            if matches!(source, ChartsSource::Arso { .. }) {
                ui.add_space(6.0);
                widgets::status_pill(ui, "ARSO Bežigrad", theme::WARM);
            }
            if loading {
                ui.spinner();
            }
        });
        let until = history
            .and_then(|h| h.temperature.last())
            .map_or_else(String::new, |p| {
                format!(" · up to {}", charts::clock(p.minutes))
            });
        match source {
            ChartsSource::Koseze(freshness) => {
                ui.label(muted(format!(
                    "Ljubljana Koseze, read from the station's graphs{until}"
                )));
                if let Some(Freshness::Stale(age)) = freshness {
                    ui.label(
                        RichText::new(format!(
                            "⚠  No fresh data from the station — last measurement was {}.",
                            time::format_age(*age)
                        ))
                        .color(theme::WARM),
                    );
                }
            }
            ChartsSource::Arso { reason, .. } => {
                ui.label(muted(format!(
                    "ARSO · Ljubljana Bežigrad, 10-minute observations{until}"
                )));
                ui.label(
                    RichText::new(format!(
                        "⚠  {reason}. Showing live 24-hour charts from ARSO Ljubljana Bežigrad."
                    ))
                    .color(theme::WARM),
                );
            }
        }
        if let Some(err) = error {
            ui.label(
                RichText::new(format!("⚠  Could not load the charts: {err}")).color(theme::BAD),
            );
        }
        ui.add_space(10.0);
        match history {
            Some(history) => {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| charts::show(ui, history));
            }
            None if loading => {
                let message = match source {
                    ChartsSource::Koseze(_) => "Reading the station's graphs…",
                    ChartsSource::Arso { .. } => "Loading ARSO Bežigrad 24-hour history…",
                };
                ui.label(muted(message));
            }
            None => {}
        }
    }
}

enum ChartsSource<'a> {
    Koseze(Option<Freshness>),
    Arso {
        history: &'a ArsoHistory,
        reason: String,
    },
}

struct ArsoHistory {
    history: Option<history::History>,
    error: Option<String>,
    pending: Option<Receiver<Result<history::History, String>>>,
    fetched: Option<Instant>,
}

impl ArsoHistory {
    fn new() -> Self {
        Self {
            history: None,
            error: None,
            pending: None,
            fetched: None,
        }
    }

    fn refresh_if_due(&mut self, ctx: &egui::Context) {
        let due = self
            .fetched
            .is_none_or(|at| at.elapsed() >= sky::PICKUP_PERIOD);
        if self.pending.is_some() || !due {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(history::fetch_arso());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
        self.fetched = Some(Instant::now());
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("download thread stopped unexpectedly".into()),
        };
        self.pending = None;
        match result {
            Ok(history) => {
                self.history = Some(history);
                self.error = None;
            }
            Err(e) => {
                self.error = Some(e);
                self.fetched = None;
            }
        }
    }
}

enum Map {
    Loading(Receiver<Result<map::Map, String>>),
    /// The map and its attribution.
    Ready(egui::TextureHandle, String),
    Failed(String),
}

impl Map {
    fn load(ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(map::load());
            ctx.request_repaint();
        });
        Map::Loading(rx)
    }
}

impl MeteoApp {
    fn new(ctx: egui::Context, storage: Option<&dyn eframe::Storage>) -> Self {
        let saved = |key| storage.and_then(|s| s.get_string(key));
        let mut app = Self {
            map: Map::load(&ctx),
            #[cfg(windows)]
            tray: tray::Tray::new(&ctx)
                .inspect_err(|e| eprintln!("tray icon unavailable: {e}"))
                .ok(),
            ctx,
            data: None,
            arso: None,
            error: None,
            pending: None,
            last_fetch: Instant::now(),
            sky: None,
            sun: None,
            extras: sky::Extras::default(),
            sky_pending: None,
            sky_fetched: None,
            air_quality: None,
            air_quality_pending: None,
            air_quality_fetched: None,
            quitting: false,
            #[cfg(windows)]
            start_in_tray: std::env::args().any(|arg| arg == tray::TRAY_ARG),
            #[cfg(not(windows))]
            start_in_tray: false,
            charts: None,
            charts_placement: saved(CHARTS_PLACEMENT_KEY)
                .as_deref()
                .and_then(Placement::parse),
            arso_history: ArsoHistory::new(),
            weather: weather_map::WeatherMap::new(),
            weather_window: None,
            weather_placement: saved(WEATHER_PLACEMENT_KEY)
                .as_deref()
                .and_then(Placement::parse),
            webcam: webcam::Webcam::new(),
            webcam_window: None,
            webcam_placement: saved(WEBCAM_PLACEMENT_KEY)
                .as_deref()
                .and_then(Placement::parse),
            alerts: alerts::Watch::new(saved(ALERTS_KEY).as_deref()),
            alert_clicks: mpsc::channel(),
        };
        app.refresh();
        app
    }

    fn has_tray(&self) -> bool {
        #[cfg(windows)]
        return self.tray.is_some();
        #[cfg(not(windows))]
        false
    }

    #[cfg(windows)]
    fn handle_tray(&mut self, ctx: &egui::Context) {
        while let Some(command) = self.tray.as_ref().and_then(tray::Tray::poll) {
            match command {
                tray::Command::Show => show_window(ctx),
                tray::Command::Refresh => self.force_refresh(),
                tray::Command::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    /// Which station's readings to display right now, falling back to ARSO
    /// Ljubljana Bežigrad when Koseze is stale or unreachable.
    fn active_data(&self, now: i64) -> Option<ActiveData<'_>> {
        select_active_data(self.data.as_ref(), self.arso.as_ref(), self.error.is_some(), now)
    }

    fn update_tray(&self) {
        #[cfg(windows)]
        if let Some(tray) = &self.tray {
            let now = time::now();
            let sky = self.sky.as_ref().map(|(sky, _)| sky);
            let (temp, status, mut tooltip) = match self.active_data(now) {
                Some(ActiveData::Koseze(d)) => (
                    number(value_of(d.reading("temperatura"))),
                    tray::Status::Fresh,
                    tray_summary(d, sky, Freshness::Fresh),
                ),
                Some(ActiveData::ArsoFallback { arso, koseze }) => (
                    number(value_of(arso.reading("temperatura"))),
                    tray::Status::Fallback,
                    tray_fallback_summary(arso, koseze, sky, now),
                ),
                Some(ActiveData::StaleKoseze(d, freshness)) => (
                    None,
                    tray::Status::Stale,
                    tray_summary(d, sky, freshness),
                ),
                None => (None, tray::Status::Fresh, "MeteoCraft".to_owned()),
            };
            if self.error.is_some() && !matches!(self.active_data(now), Some(ActiveData::ArsoFallback { .. })) {
                tooltip.push_str("\nOffline – showing the last data received");
            }
            tray.update(temp, status, sky, &tooltip);
        }
    }

    fn refresh_interval(&self) -> Duration {
        if self.data.is_none() {
            RETRY_INTERVAL
        } else {
            REFRESH_INTERVAL
        }
    }

    /// Manual refresh: also re-fetches ARSO right away instead of waiting for its 10-minute cadence.
    fn force_refresh(&mut self) {
        self.sky_fetched = None;
        self.air_quality_fetched = None;
        self.arso_history.fetched = None;
        self.refresh();
    }

    fn refresh(&mut self) {
        self.weather.request_refresh();
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(station::fetch());
            ctx.request_repaint();
        });
        self.pending = Some(rx);
        self.last_fetch = Instant::now();

        let sky_due = self
            .sky_fetched
            .is_none_or(|at| at.elapsed() >= sky::PICKUP_PERIOD);
        if self.sky_pending.is_none() && sky_due {
            let (tx, rx) = mpsc::channel();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(sky::fetch());
                ctx.request_repaint();
            });
            self.sky_pending = Some(rx);
            self.sky_fetched = Some(Instant::now());
        }

        let aq_due = self
            .air_quality_fetched
            .is_none_or(|at| at.elapsed() >= air_quality::PICKUP_PERIOD);
        if self.air_quality_pending.is_none() && aq_due {
            let (tx, rx) = mpsc::channel();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(air_quality::fetch());
                ctx.request_repaint();
            });
            self.air_quality_pending = Some(rx);
            self.air_quality_fetched = Some(Instant::now());
        }
    }

    fn poll_air_quality(&mut self) {
        let Some(rx) = &self.air_quality_pending else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("download thread stopped unexpectedly".into()),
        };
        self.air_quality_pending = None;
        match result {
            Ok(reading) => {
                if let Some(alert) = self.alerts.check_air_quality(&reading) {
                    self.notify(&alert.title, &alert.body);
                }
                self.air_quality = Some(reading);
            }
            Err(e) => {
                eprintln!("ARSO air quality unavailable: {e}");
                self.air_quality_fetched = None;
            }
        }
    }

    fn poll_sky(&mut self) {
        let Some(rx) = &self.sky_pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("download thread stopped unexpectedly".into()),
        };
        self.sky_pending = None;
        match result {
            Ok(obs) => {
                if let Some(sky) = obs.sky {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [SKY_ICON_PIXELS; 2],
                        &sky::icon::render(&sky, SKY_ICON_PIXELS, 3.0),
                    );
                    let texture = self.ctx.load_texture(
                        "sky-icon",
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.sky = Some((sky, texture));
                }
                if let Some(station) = obs.station {
                    self.arso = Some(station);
                }
                if let Some(sun) = obs.sun {
                    self.sun = Some(sun);
                }
                if obs.extras.has_any() || obs.extras.station_pressure_hpa.is_some() {
                    self.extras = obs.extras;
                }
                if !obs.webcams.is_empty() {
                    self.webcam.set_feeds(obs.webcams);
                }
                self.update_tray();
            }
            Err(e) => {
                // Keep the last observation and try again with the next refresh.
                eprintln!("ARSO observation unavailable: {e}");
                self.sky_fetched = None;
            }
        }
    }

    fn poll_fetch(&mut self) {
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(FetchError::Http(
                "download thread stopped unexpectedly".into(),
            )),
        };
        self.pending = None;
        match result {
            Ok(data) => {
                if data.freshness(time::now()).is_fresh() {
                    let conditions = alerts::Conditions::of(&data);
                    for alert in self.alerts.check(Instant::now(), &conditions) {
                        self.notify(&alert.title, &alert.body);
                    }
                }
                self.data = Some(data);
                self.error = None;
                // The graphs are regenerated on the server alongside the data.
                self.ctx.forget_all_images();
                if let Some(charts) = &mut self.charts {
                    charts.load(&self.ctx);
                }
                if matches!(self.map, Map::Failed(_)) {
                    self.map = Map::load(&self.ctx);
                }
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.update_tray();
    }

    fn poll_map(&mut self) {
        let Map::Loading(rx) = &self.map else { return };
        self.map = match rx.try_recv() {
            Ok(Ok(map)) => Map::Ready(
                self.ctx
                    .load_texture("koseze-map", map.image, egui::TextureOptions::LINEAR),
                map.attribution,
            ),
            Ok(Err(e)) => Map::Failed(e),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Map::Failed("map thread stopped unexpectedly".into())
            }
        };
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let rect = ui.clip_rect();
        widgets::horizontal_gradient(ui.painter(), rect, theme::HEADER_LEFT, theme::HEADER_RIGHT);
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.35)),
        );

        if ui.available_width() < 720.0 {
            ui.horizontal(|ui| {
                let title = self.title_block(ui);
                self.sky_badge(ui, rect.center().x, title.center().y);
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                self.status(ui);
                self.countdown(ui);
                self.refresh_button(ui);
                self.alerts_button(ui);
            });
        } else {
            ui.horizontal(|ui| {
                let title = self.title_block(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.refresh_button(ui);
                    self.alerts_button(ui);
                    self.countdown(ui);
                    self.status(ui);
                    self.sky_badge(ui, rect.center().x, title.center().y);
                });
            });
        }
    }

    /// The weather symbol and its description, centered on `center_x` as far as the
    /// space left between the header's other parts allows.
    fn sky_badge(&self, ui: &mut egui::Ui, center_x: f32, center_y: f32) {
        let Some((sky, texture)) = &self.sky else {
            return;
        };
        const GAP: f32 = 10.0;
        const MARGIN: f32 = 16.0;
        let painter = ui.painter();
        let title = painter.layout_no_wrap(
            sky.description.clone(),
            FontId::proportional(19.0),
            theme::TEXT,
        );
        let source = painter.layout_no_wrap(
            format!("{} · {}", sky::SOURCE, sky.observed),
            FontId::proportional(12.0),
            theme::MUTED,
        );
        let text_width = title.size().x.max(source.size().x);

        let free = ui
            .available_rect_before_wrap()
            .shrink2(Vec2::new(MARGIN, 0.0));
        let with_text = SKY_ICON_SIZE + GAP + text_width;
        let width = if free.width() >= with_text {
            with_text
        } else if free.width() >= SKY_ICON_SIZE {
            SKY_ICON_SIZE
        } else {
            return;
        };
        let x = center_x.clamp(free.left() + width / 2.0, free.right() - width / 2.0);
        let badge = Rect::from_center_size(Pos2::new(x, center_y), Vec2::new(width, SKY_ICON_SIZE));

        let icon = Rect::from_min_size(badge.min, Vec2::splat(SKY_ICON_SIZE));
        egui::Image::new((texture.id(), icon.size())).paint_at(ui, icon);
        if width == with_text {
            let top = badge.center().y - (title.size().y + source.size().y) / 2.0;
            let left = icon.right() + GAP;
            let painter = ui.painter();
            painter.galley(Pos2::new(left, top), title.clone(), theme::TEXT);
            painter.galley(Pos2::new(left, top + title.size().y), source, theme::MUTED);
        }
        let response = ui
            .interact(badge, ui.scope_id().with("sky-badge"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{} – observed by ARSO at Ljubljana Bežigrad, about 3 km east of Koseze, at {}\n\
                 Click to open ARSO's forecast for Ljubljana",
                sky.description, sky.observed
            ));
        if response.clicked() {
            open_in_window(ui.ctx(), sky::FORECAST_URL, self.has_tray());
        }
    }

    fn title_block(&self, ui: &mut egui::Ui) -> Rect {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("☁  METEOCRAFT")
                    .size(12.0)
                    .strong()
                    .color(theme::ACCENT),
            );
            ui.label(
                RichText::new("Ljubljana Koseze")
                    .size(28.0)
                    .strong()
                    .color(theme::TEXT),
            );
            let now = time::now();
            let (subtitle, color) = match self.active_data(now) {
                Some(ActiveData::Koseze(d)) => {
                    let when = d.last_measurement.replace(" ob ", " at ");
                    (
                        format!("Weather station  ·  last measurement {when}"),
                        theme::MUTED,
                    )
                }
                Some(ActiveData::ArsoFallback { arso, koseze }) => {
                    let arso_when = arso.last_measurement.replace(" ob ", " at ");
                    let reason = match koseze {
                        Some(k) => match k.freshness(now) {
                            Freshness::Stale(age) => {
                                format!("Koseze last updated {}", time::format_age(age))
                            }
                            _ => "Koseze age unknown".to_owned(),
                        },
                        None => "Koseze unreachable".to_owned(),
                    };
                    (
                        format!(
                            "Showing ARSO · Ljubljana Bežigrad ({arso_when})  ·  {reason}"
                        ),
                        theme::WARM,
                    )
                }
                Some(ActiveData::StaleKoseze(d, freshness)) => {
                    let when = d.last_measurement.replace(" ob ", " at ");
                    let detail = match freshness {
                        Freshness::Stale(age) => time::format_age(age),
                        _ => "age unknown".to_owned(),
                    };
                    (
                        format!("Weather station  ·  last measurement {when} ({detail})"),
                        theme::WARM,
                    )
                }
                None => ("Weather station".to_owned(), theme::MUTED),
            };
            ui.label(RichText::new(subtitle).size(13.5).color(color));
        })
        .response
        .rect
    }

    fn status(&self, ui: &mut egui::Ui) {
        if self.pending.is_some() {
            widgets::status_pill(ui, "Updating", theme::ACCENT);
            return;
        }
        let now = time::now();
        match self.active_data(now) {
            Some(ActiveData::Koseze(_)) => {
                if let Some(err) = &self.error {
                    widgets::status_pill(ui, "Offline", theme::BAD).on_hover_text(err);
                } else {
                    widgets::status_pill(ui, "Live", theme::GOOD);
                }
            }
            Some(ActiveData::ArsoFallback { arso, koseze }) => {
                let arso_when = arso.last_measurement.replace(" ob ", " at ");
                let hover = match koseze {
                    Some(k) => match k.freshness(now) {
                        Freshness::Stale(age) => format!(
                            "Ljubljana Koseze has no fresh data (last measurement {}). \
                             Showing live ARSO Ljubljana Bežigrad readings from {arso_when}.",
                            time::format_age(age),
                        ),
                        _ => format!(
                            "Ljubljana Koseze measurement age is unknown. \
                             Showing live ARSO Ljubljana Bežigrad readings from {arso_when}."
                        ),
                    },
                    None => format!(
                        "Ljubljana Koseze could not be reached. \
                         Showing live ARSO Ljubljana Bežigrad readings from {arso_when}."
                    ),
                };
                widgets::status_pill(ui, "ARSO fallback", theme::WARM).on_hover_text(hover);
            }
            Some(ActiveData::StaleKoseze(_, freshness)) => {
                if let Some(err) = &self.error {
                    widgets::status_pill(ui, "Offline", theme::BAD).on_hover_text(err);
                } else {
                    let hover = match freshness {
                        Freshness::Stale(age) => format!(
                            "No fresh data from the station — last measurement was {}",
                            time::format_age(age)
                        ),
                        _ => "Could not tell when the last measurement was taken".to_owned(),
                    };
                    widgets::status_pill(ui, "Stale", theme::WARM).on_hover_text(hover);
                }
            }
            None => {
                if let Some(err) = &self.error {
                    widgets::status_pill(ui, "Offline", theme::BAD).on_hover_text(err);
                }
            }
        }
    }

    fn countdown(&self, ui: &mut egui::Ui) {
        if self.pending.is_none() {
            let left = self
                .refresh_interval()
                .saturating_sub(self.last_fetch.elapsed());
            ui.label(
                muted(format!(
                    "next update in {}:{:02}",
                    left.as_secs() / 60,
                    left.as_secs() % 60
                ))
                .size(12.5),
            );
        }
    }

    fn refresh_button(&mut self, ui: &mut egui::Ui) {
        let button = egui::Button::new(RichText::new("⟳  Refresh").strong());
        if ui.add_enabled(self.pending.is_none(), button).clicked() {
            self.force_refresh();
        }
    }

    /// Which alerts to send, in a menu that stays open while they are ticked.
    fn alerts_button(&mut self, ui: &mut egui::Ui) {
        let any = alerts::Kind::ALL
            .into_iter()
            .any(|kind| self.alerts.is_enabled(kind));
        let label = if any {
            "🔔  Alerts"
        } else {
            "🔕  Alerts off"
        };
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let response = egui::containers::menu::MenuButton::new(RichText::new(label).strong())
            .config(config)
            .ui(ui, |ui| {
                ui.set_width(300.0);
                ui.label(muted("Notify me when…"));
                ui.add_space(4.0);
                for kind in alerts::Kind::ALL {
                    let mut enabled = self.alerts.is_enabled(kind);
                    if ui.checkbox(&mut enabled, kind.name()).changed() {
                        self.alerts.set_enabled(kind, enabled);
                    }
                    ui.indent(kind.name(), |ui| ui.label(muted(kind.rule()).size(12.0)));
                    ui.add_space(2.0);
                }
                ui.separator();
                if ui.button("Send a test notification").clicked() {
                    self.notify(
                        "🔔 MeteoCraft alerts",
                        "Alerts about the weather at Koseze will look like this.",
                    );
                }
            });
        response.0.on_hover_text(
            "Windows notifications for frost, wind, rain, approaching rain, falling pressure and poor air quality",
        );
    }

    fn notify(&self, title: &str, body: &str) {
        #[cfg(windows)]
        {
            let (clicks, ctx) = (self.alert_clicks.0.clone(), self.ctx.clone());
            notify::show(title, body, move || {
                let _ = clicks.send(());
                ctx.request_repaint();
            });
        }
        #[cfg(not(windows))]
        let _ = (title, body);
    }

    fn footer(&self, ui: &mut egui::Ui) {
        let fallback = matches!(
            self.active_data(time::now()),
            Some(ActiveData::ArsoFallback { .. })
        );
        ui.horizontal_wrapped(|ui| {
            if fallback {
                ui.label(
                    muted(
                        "Fallback readings from ARSO Ljubljana Bežigrad (~3 km east) while \
                         Koseze station data is unavailable.",
                    )
                    .size(12.0),
                );
                ui.hyperlink_to(
                    RichText::new("meteo.arso.gov.si ↗").size(12.0),
                    sky::SOURCE_URL,
                );
                ui.label(muted("·").size(12.0));
                ui.hyperlink_to(
                    RichText::new("vreme.zajcek.org/koseze ↗").size(12.0),
                    station::STATION_URL,
                );
            } else {
                ui.label(
                    muted(
                        "Unofficial data from a private LaCrosse WS2300 station, not part of the \
                         ARSO network. For information only.",
                    )
                    .size(12.0),
                );
                ui.hyperlink_to(
                    RichText::new("vreme.zajcek.org/koseze ↗").size(12.0),
                    station::STATION_URL,
                );
            }
        });
    }
}

impl eframe::App for MeteoApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        self.handle_tray(ctx);
        if self.alert_clicks.1.try_iter().count() > 0 {
            show_window(ctx);
        }
        // eframe shows the window after the first frame, then applies this frame's commands.
        if std::mem::take(&mut self.start_in_tray) && self.has_tray() {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
        // With a tray icon, closing the window only hides it; Quit is in the tray menu.
        if ctx.input(|i| i.viewport().close_requested()) && self.has_tray() && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            egui::Popup::close_all(ctx);
        }
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(ChartsWindow::request_id()))
            .is_some()
        {
            self.open_charts(ctx);
        }
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(weather_map::WeatherMap::request_id()))
            .is_some()
        {
            self.open_weather(ctx);
        }
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(webcam::Webcam::request_id()))
            .is_some()
        {
            self.open_webcam(ctx);
        }
        self.poll_fetch();
        self.poll_sky();
        self.poll_air_quality();
        self.poll_map();
        self.arso_history.refresh_if_due(ctx);
        self.arso_history.poll();
        self.weather.refresh_if_due(ctx);
        self.weather.poll(ctx);
        self.webcam.poll(ctx);
        if let Some(alert) = self.alerts.check_radar(self.weather.nearby_rain()) {
            self.notify(&alert.title, &alert.body);
        }
        if let Some(charts) = &mut self.charts {
            charts.poll();
        }
        if self.last_fetch.elapsed() >= self.refresh_interval() {
            self.refresh();
        }
        // Repaint once a second so the countdown stays current.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(theme::HEADER_RIGHT)
                    .inner_margin(Margin::symmetric(28, 18)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.header(ui));

        egui::Panel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin::symmetric(28, 10)),
            )
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));

        let has_tray = self.has_tray();
        let now = time::now();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG))
            .show(ui, |ui| {
                if self.active_data(now).is_none() {
                    self.placeholder(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(28, 20))
                            .show(ui, |ui| {
                                let active = select_active_data(
                                    self.data.as_ref(),
                                    self.arso.as_ref(),
                                    self.error.is_some(),
                                    now,
                                );
                                let (data, mode, koseze_records) = match active {
                                    Some(ActiveData::Koseze(d)) => {
                                        if let Some(err) = &self.error {
                                            banner(
                                                ui,
                                                theme::BAD,
                                                &format!("⚠  Showing the last data received. {err}"),
                                            );
                                        }
                                        (d, DisplayMode::Live, None)
                                    }
                                    Some(ActiveData::ArsoFallback { arso, koseze }) => {
                                        let arso_when = arso.last_measurement.replace(" ob ", " at ");
                                        let message = match koseze {
                                            Some(k) => match k.freshness(now) {
                                                Freshness::Stale(age) => format!(
                                                    "⚠  Koseze station data is outdated (last \
                                                     measurement {}, {}). Showing live data from \
                                                     ARSO Ljubljana Bežigrad ({arso_when}) instead.",
                                                    k.last_measurement.replace(" ob ", " at "),
                                                    time::format_age(age),
                                                ),
                                                _ => format!(
                                                    "⚠  Koseze station data age is unknown. \
                                                     Showing live data from ARSO Ljubljana \
                                                     Bežigrad ({arso_when}) instead."
                                                ),
                                            },
                                            None => format!(
                                                "⚠  Koseze station is unreachable. Showing live \
                                                 data from ARSO Ljubljana Bežigrad ({arso_when}) \
                                                 instead."
                                            ),
                                        };
                                        banner(ui, theme::WARM, &message);
                                        (arso, DisplayMode::ArsoFallback, koseze)
                                    }
                                    Some(ActiveData::StaleKoseze(d, freshness)) => {
                                        if let Some(err) = &self.error {
                                            banner(
                                                ui,
                                                theme::BAD,
                                                &format!("⚠  Showing the last data received. {err}"),
                                            );
                                        } else if let Freshness::Stale(age) = freshness {
                                            banner(
                                                ui,
                                                theme::WARM,
                                                &format!(
                                                    "⚠  No fresh data from the station — last \
                                                     measurement was {} ({}). The readings below \
                                                     are outdated.",
                                                    d.last_measurement.replace(" ob ", " at "),
                                                    time::format_age(age),
                                                ),
                                            );
                                        } else {
                                            banner(
                                                ui,
                                                theme::WARM,
                                                "⚠  Could not tell how fresh the station data is \
                                                 — the last measurement time could not be read.",
                                            );
                                        }
                                        (d, DisplayMode::Stale, None)
                                    }
                                    None => return,
                                };
                                let view = DashboardView {
                                    data,
                                    mode,
                                    koseze_backup: koseze_records,
                                    arso_history: &self.arso_history,
                                    sun: self.sun,
                                    extras: self.extras,
                                    air_quality: self.air_quality.as_ref(),
                                };
                                dashboard(
                                    ui,
                                    &view,
                                    &self.map,
                                    &mut self.weather,
                                    &mut self.webcam,
                                    has_tray,
                                );
                            });
                    });
            });

        self.show_charts(ui.ctx());
        self.show_weather(ui.ctx());
        self.show_webcam(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string(ALERTS_KEY, self.alerts.settings());
        if let Some(placement) = self.charts_placement {
            storage.set_string(CHARTS_PLACEMENT_KEY, placement.to_text());
        }
        if let Some(placement) = self.weather_placement {
            storage.set_string(WEATHER_PLACEMENT_KEY, placement.to_text());
        }
        if let Some(placement) = self.webcam_placement {
            storage.set_string(WEBCAM_PLACEMENT_KEY, placement.to_text());
        }
    }
}

fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

impl MeteoApp {
    fn open_charts(&mut self, ctx: &egui::Context) {
        let is_arso = matches!(
            self.active_data(time::now()),
            Some(ActiveData::ArsoFallback { .. })
        );
        if is_arso {
            self.arso_history.refresh_if_due(ctx);
        }
        match &mut self.charts {
            Some(_) => {
                ctx.send_viewport_cmd_to(ChartsWindow::viewport_id(), ViewportCommand::Focus)
            }
            None => {
                let mut charts = ChartsWindow::new(self.charts_placement, ctx);
                if !is_arso {
                    charts.load(ctx);
                }
                self.charts = Some(charts);
            }
        }
    }

    fn show_charts(&mut self, ctx: &egui::Context) {
        let Some(charts) = &self.charts else { return };
        let now = time::now();
        let source = match self.active_data(now) {
            Some(ActiveData::ArsoFallback { koseze, .. }) => {
                let reason = match koseze {
                    Some(k) => match k.freshness(now) {
                        Freshness::Stale(age) => format!(
                            "Koseze station data is outdated (last measurement {})",
                            time::format_age(age)
                        ),
                        _ => "Koseze station data age is unknown".to_owned(),
                    },
                    None => "Koseze station is unreachable".to_owned(),
                };
                ChartsSource::Arso {
                    history: &self.arso_history,
                    reason,
                }
            }
            _ => ChartsSource::Koseze(self.data.as_ref().map(|d| d.freshness(now))),
        };
        let (close, placement) = charts.opening.show(
            ctx,
            ChartsWindow::viewport_id(),
            "MeteoCraft – Last 24 hours",
            Vec2::new(480.0, 400.0),
            |ui| charts.ui(ui, &source),
        );
        if placement.is_some() {
            self.charts_placement = placement;
        }
        if close {
            self.charts = None;
        }
    }

    fn weather_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("weather-map")
    }

    fn open_weather(&mut self, ctx: &egui::Context) {
        if self.weather_window.is_some() {
            ctx.send_viewport_cmd_to(Self::weather_viewport_id(), ViewportCommand::Focus);
            return;
        }
        self.weather_window = Some(Opening::new(self.weather_placement, WEATHER_WINDOW_SIZE, ctx));
        self.weather.rewind();
    }

    fn show_weather(&mut self, ctx: &egui::Context) {
        let Some(opening) = self.weather_window else { return };
        let weather = &mut self.weather;
        let (close, placement) = opening.show(
            ctx,
            Self::weather_viewport_id(),
            "MeteoCraft – Clouds and radar",
            Vec2::new(560.0, 420.0),
            |ui| weather.window(ui),
        );
        if placement.is_some() {
            self.weather_placement = placement;
        }
        if close {
            self.weather_window = None;
        }
    }

    fn webcam_viewport_id() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("live-webcam")
    }

    fn open_webcam(&mut self, ctx: &egui::Context) {
        if self.webcam_window.is_some() {
            ctx.send_viewport_cmd_to(Self::webcam_viewport_id(), ViewportCommand::Focus);
            return;
        }
        self.webcam_window = Some(Opening::new(self.webcam_placement, WEBCAM_WINDOW_SIZE, ctx));
    }

    fn show_webcam(&mut self, ctx: &egui::Context) {
        let Some(opening) = self.webcam_window else { return };
        let webcam = &mut self.webcam;
        let (close, placement) = opening.show(
            ctx,
            Self::webcam_viewport_id(),
            "MeteoCraft – Live sky cam",
            Vec2::new(560.0, 460.0),
            |ui| webcam.window(ui),
        );
        if placement.is_some() {
            self.webcam_placement = placement;
        }
        if close {
            self.webcam_window = None;
        }
    }
}

impl MeteoApp {
    fn placeholder(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 3.0);
            if self.pending.is_some() {
                ui.spinner();
                ui.label(muted("Loading station data…"));
            } else {
                ui.label(RichText::new("⚠").size(36.0).color(theme::BAD));
                ui.label(
                    RichText::new("Could not load station data")
                        .size(18.0)
                        .color(theme::TEXT),
                );
                if let Some(err) = &self.error {
                    ui.label(muted(err.as_str()));
                }
                ui.add_space(8.0);
                if ui.button("⟳  Try again").clicked() {
                    self.force_refresh();
                }
            }
        });
    }
}

fn banner(ui: &mut egui::Ui, color: egui::Color32, message: &str) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(message).color(color));
        });
    ui.add_space(12.0);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DisplayMode {
    Live,
    ArsoFallback,
    Stale,
}

struct DashboardView<'a> {
    data: &'a StationData,
    mode: DisplayMode,
    koseze_backup: Option<&'a StationData>,
    arso_history: &'a ArsoHistory,
    sun: Option<sky::SunTimes>,
    extras: sky::Extras,
    air_quality: Option<&'a air_quality::Reading>,
}

fn dashboard(
    ui: &mut egui::Ui,
    view: &DashboardView<'_>,
    map: &Map,
    weather: &mut weather_map::WeatherMap,
    webcam: &mut webcam::Webcam,
    has_tray: bool,
) {
    let data = view.data;
    let mode = view.mode;
    let sun = view.sun;
    let extras = view.extras;
    let aq = view.air_quality;
    let is_arso = mode == DisplayMode::ArsoFallback;
    let arso_today = if is_arso {
        view.arso_history.history.as_ref()
    } else {
        None
    };
    let pressure_trend = view
        .arso_history
        .history
        .as_ref()
        .and_then(history::History::pressure_trend_3h);
    widgets::card_rows(
        ui,
        "overview",
        300.0,
        vec![
            Box::new(move |ui| now_card(ui, data, mode, arso_today)),
            Box::new(move |ui| astronomy_card(ui, sun)),
            Box::new(move |ui| wind_card(ui, &data.wind, is_arso)),
        ],
    );

    let metrics: Vec<CardFn> = vec![
        Box::new(move |ui| {
            pressure_tile(
                ui,
                data,
                is_arso,
                arso_today,
                pressure_trend,
                extras.station_pressure_hpa,
            )
        }),
        Box::new(move |ui| humidity_tile(ui, data, is_arso, arso_today)),
        Box::new(|ui| precipitation_tile(ui, data)),
        Box::new(|ui| snow_tile(ui, data)),
    ];
    widgets::card_rows(ui, "metrics", 210.0, metrics);

    if aq.is_some() || extras.has_any() {
        let extra_tiles: Vec<CardFn> = vec![
            Box::new(move |ui| air_quality_tile(ui, aq)),
            Box::new(move |ui| visibility_tile(ui, extras.visibility_km)),
            Box::new(move |ui| ground_temp_tile(ui, extras.ground_temp_c, extras.soil_temp_c)),
            Box::new(move |ui| solar_tile(ui, extras.solar_rad_wm2, extras.diffuse_rad_wm2)),
        ];
        widgets::card_rows(ui, "extras", 210.0, extra_tiles);
    }

    let maps: Vec<CardFn> = vec![
        Box::new(move |ui| map_card(ui, map, has_tray)),
        Box::new(|ui| weather.card(ui)),
        Box::new(|ui| webcam.card(ui)),
    ];
    widgets::card_rows(ui, "maps", 300.0, maps);

    if !data.daily.is_empty() {
        widgets::card_rows(ui, "daily", 0.0, vec![Box::new(|ui| daily_stats(ui, data))]);
    }
    if !data.records.is_empty() {
        widgets::card_rows(
            ui,
            "records",
            0.0,
            vec![Box::new(|ui| records(ui, data, "All-time records"))],
        );
    } else if let Some(koseze) = view.koseze_backup.filter(|k| !k.records.is_empty()) {
        widgets::card_rows(
            ui,
            "records",
            0.0,
            vec![Box::new(|ui| {
                records(ui, koseze, "All-time records (Koseze)")
            })],
        );
    }

    if is_arso {
        let arso_history = view.arso_history;
        let graphs: Vec<CardFn> = vec![
            Box::new(move |ui| arso_graph_card(ui, arso_history, charts::Preview::Temperature)),
            Box::new(move |ui| arso_graph_card(ui, arso_history, charts::Preview::Pressure)),
        ];
        widgets::card_rows(ui, "graphs", 360.0, graphs);
    } else {
        let graphs: Vec<CardFn> = vec![
            Box::new(|ui| image_card(ui, "📈", "Temperature and wind chill", "graf.png")),
            Box::new(|ui| image_card(ui, "📉", "Air pressure", "graf_tlak.png")),
        ];
        widgets::card_rows(ui, "graphs", 300.0, graphs);
    }
}

fn now_card(
    ui: &mut egui::Ui,
    data: &StationData,
    mode: DisplayMode,
    arso_history: Option<&history::History>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("🌡").size(17.0).color(theme::ACCENT));
        ui.label(RichText::new("Now").size(16.0).strong().color(theme::TEXT));
        match mode {
            DisplayMode::Live => {}
            DisplayMode::ArsoFallback => {
                ui.add_space(6.0);
                widgets::status_pill(ui, "ARSO Bežigrad", theme::WARM);
            }
            DisplayMode::Stale => {
                ui.add_space(6.0);
                widgets::status_pill(ui, "Not fresh", theme::WARM);
            }
        }
    });
    ui.add_space(6.0);
    let temp_text = value_of(data.reading("temperatura"));
    let temp = number(temp_text);
    let temp_color = if mode == DisplayMode::Stale {
        theme::MUTED
    } else {
        temp.map_or(theme::TEXT, theme::temperature_color)
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new(temp_text).size(52.0).color(temp_color));
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(conditions(data))
                    .size(15.5)
                    .color(theme::TEXT),
            );
            ui.label(muted(format!(
                "Feels like {}",
                value_of(data.reading("občutek mraza"))
            )));
            ui.label(muted(format!(
                "Dew point {}",
                value_of(data.reading("rosišče"))
            )));
        });
    });

    let today_stat = data
        .daily_stat("temperatura")
        .or_else(|| arso_history.and_then(|h| h.today_stat("temperatura")));
    if let Some(stat) = today_stat {
        let min = stat.min.as_deref().and_then(number);
        let max = stat.max.as_deref().and_then(number);
        if let (Some(mut min), Some(mut max)) = (min, max) {
            if let Some(cur) = temp {
                min = min.min(cur);
                max = max.max(cur);
            }
            ui.add_space(10.0);
            caption(ui, "Today");
            ui.add_space(2.0);
            let avg = stat.avg.as_deref().and_then(number);
            widgets::temperature_range(ui, min, max, avg, temp);
        }
    }
}

fn astronomy_card(ui: &mut egui::Ui, sun: Option<sky::SunTimes>) {
    let now = time::now();
    let moon = moon::MoonPhase::at(now);
    let (zodiac_symbol, zodiac_name) = moon::zodiac_sign(now);

    ui.horizontal(|ui| {
        ui.label(RichText::new("✨").size(16.0).color(theme::ACCENT));
        ui.label(
            RichText::new("Sun & Moon")
                .size(16.0)
                .strong()
                .color(theme::TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{zodiac_symbol} {zodiac_name}"))
                    .size(12.5)
                    .color(theme::MUTED),
            )
            .on_hover_text(format!("Sun in {zodiac_name}"));
        });
    });
    ui.add_space(6.0);

    let daylight = moon::DaylightInfo::at(now, sun);
    let sun_tip = daylight.tooltip();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        widgets::sun_horizon(ui, true, 16.0).on_hover_text(&sun_tip);
        ui.label(RichText::new(daylight.sunrise()).size(13.5).color(theme::TEXT))
            .on_hover_text(&sun_tip);
        ui.add_space(10.0);
        widgets::sun_horizon(ui, false, 16.0).on_hover_text(&sun_tip);
        ui.label(RichText::new(daylight.sunset()).size(13.5).color(theme::TEXT))
            .on_hover_text(&sun_tip);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(muted(daylight.daylight_duration()).size(12.0))
                .on_hover_text(&sun_tip);
        });
    });
    ui.add_space(3.0);
    widgets::daylight_bar(ui, &daylight).on_hover_text(&sun_tip);
    ui.horizontal(|ui| {
        let status_color = if daylight.is_daylight() {
            theme::WARM
        } else {
            theme::MUTED
        };
        ui.label(
            RichText::new(daylight.status_text())
                .size(11.5)
                .color(status_color),
        )
        .on_hover_text(&sun_tip);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(muted(daylight.twilight_summary()).size(11.5))
                .on_hover_text(&sun_tip);
        });
    });
    ui.add_space(6.0);

    let moon_tip = format!(
        "{} · {}% illuminated · day {:.1} of 29.5",
        moon.name(),
        moon.percent(),
        moon.age_days
    );
    ui.horizontal(|ui| {
        widgets::moon_disc(ui, moon.angle_deg as f32, 28.0).on_hover_text(&moon_tip);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(moon.name()).size(14.0).color(theme::TEXT))
                .on_hover_text(&moon_tip);
            ui.label(
                muted(format!(
                    "{}% lit  ·  day {:.1} of 29.5",
                    moon.percent(),
                    moon.age_days
                ))
                .size(12.0),
            )
            .on_hover_text(&moon_tip);
        });
    });

    let events = moon::upcoming_events(now);
    if !events.is_empty() {
        ui.add_space(8.0);
        caption(ui, "Upcoming sky events");
        ui.add_space(3.0);
        for event in events.iter().take(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(event.icon).size(13.0))
                    .on_hover_text(&event.detail);
                ui.label(RichText::new(&event.title).size(12.5).color(theme::TEXT))
                    .on_hover_text(&event.detail);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let color = if event.days_away <= 1 {
                        theme::ACCENT
                    } else {
                        theme::MUTED
                    };
                    ui.label(RichText::new(&event.when).size(12.0).color(color))
                        .on_hover_text(&event.detail);
                });
            });
        }
    }
}

fn wind_card(ui: &mut egui::Ui, wind: &station::Wind, is_arso: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("🌬").size(17.0).color(theme::ACCENT));
        ui.label(RichText::new("Wind").size(16.0).strong().color(theme::TEXT));
        if is_arso {
            ui.add_space(6.0);
            widgets::status_pill(ui, "ARSO Bežigrad", theme::WARM);
        }
    });
    ui.add_space(6.0);
    let compass_point = wind.direction.split_whitespace().next().unwrap_or("—");
    ui.horizontal(|ui| {
        widgets::compass(ui, wind.direction_deg, 134.0);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            caption(ui, "Speed");
            match wind.speed_kmh {
                Some(kmh) => {
                    ui.label(
                        RichText::new(format!("{kmh:.1} km/h"))
                            .size(24.0)
                            .color(theme::TEXT),
                    );
                    ui.label(muted(format!("{:.1} m/s  ·  {}", kmh / 3.6, beaufort(kmh))).size(12.5));
                    if let Some(gust) = wind.gust_kmh {
                        let color = if gust >= 40.0 {
                            theme::WARM
                        } else {
                            theme::MUTED
                        };
                        ui.label(
                            RichText::new(format!("gusts {gust:.1} km/h"))
                                .size(12.5)
                                .color(color),
                        );
                    }
                }
                None => {
                    ui.label(RichText::new(&wind.speed).size(18.0).color(theme::TEXT));
                }
            }
            ui.add_space(8.0);
            caption(ui, "Direction");
            ui.label(RichText::new(compass_point).size(24.0).color(theme::TEXT));
            let mut detail = format!("from the {}", direction_name(compass_point));
            if let Some(deg) = wind.direction_deg {
                detail = format!("{deg}°  ·  {detail}");
            }
            ui.label(muted(detail).size(12.5));
        });
    });
}

fn pressure_tile(
    ui: &mut egui::Ui,
    data: &StationData,
    is_arso: bool,
    arso_history: Option<&history::History>,
    trend: Option<history::PressureTrend>,
    station_pressure: Option<f32>,
) {
    let detail = data
        .daily_stat("tlak")
        .or_else(|| arso_history.and_then(|h| h.today_stat("tlak")))
        .and_then(|s| {
            Some(format!(
                "today {} – {}",
                s.min.as_deref()?,
                s.max.as_deref()?
            ))
        })
        .unwrap_or_else(|| {
            if is_arso {
                "ARSO Bežigrad · sea level".to_owned()
            } else {
                String::new()
            }
        });
    let resp = ui
        .vertical(|ui| {
            widgets::metric(
                ui,
                "⏲",
                "Air pressure",
                theme::ACCENT,
                value_of(data.reading("zračni tlak")),
                &detail,
            );
            if let Some(trend) = trend {
                let color = if trend.delta_hpa >= 0.5 {
                    theme::GOOD
                } else if trend.delta_hpa <= -0.5 {
                    theme::WARM
                } else {
                    theme::MUTED
                };
                ui.add_space(2.0);
                ui.label(RichText::new(trend.summary()).size(12.5).color(color));
            }
        })
        .response;
    if let Some(local_p) = station_pressure {
        resp.on_hover_text(format!(
            "Sea-level pressure. Station pressure at ARSO Bežigrad (299 m): {local_p:.1} hPa"
        ));
    }
}

fn air_quality_tile(ui: &mut egui::Ui, reading: Option<&air_quality::Reading>) {
    let (label, accent, detail, fraction, tooltip) = match reading {
        Some(r) => match r.index() {
            Some(idx) => (
                idx.label(),
                idx.color(),
                r.short_detail(),
                Some(idx.fraction()),
                r.tooltip(),
            ),
            None => (
                "—",
                theme::MUTED,
                "unavailable".to_owned(),
                None,
                r.tooltip(),
            ),
        },
        None => (
            "—",
            theme::MUTED,
            "loading…".to_owned(),
            None,
            "Hourly air quality from ARSO Ljubljana".to_owned(),
        ),
    };
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("🍃").size(17.0).color(accent));
            caption(ui, "Air quality");
        });
        ui.add_space(2.0);
        ui.label(RichText::new(label).size(28.0).color(accent));
        ui.label(muted(detail).size(12.5));
        if let Some(frac) = fraction {
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_height(6.0)
                    .fill(accent)
                    .corner_radius(3),
            );
        }
    })
    .response
    .on_hover_text(tooltip);
}

fn visibility_tile(ui: &mut egui::Ui, visibility_km: Option<f32>) {
    let (value, detail, accent) = match visibility_km {
        Some(km) => {
            let formatted = if km < 10.0 {
                format!("{km:.1} km")
            } else {
                format!("{km:.0} km")
            };
            let (desc, color) = if km < 1.0 {
                ("fog", theme::BAD)
            } else if km < 2.0 {
                ("dense mist", theme::WARM)
            } else if km < 5.0 {
                ("mist / haze", theme::WARM)
            } else if km < 10.0 {
                ("moderate", theme::ACCENT)
            } else if km < 20.0 {
                ("good", theme::GOOD)
            } else {
                ("very clear", theme::GOOD)
            };
            (formatted, desc, color)
        }
        None => ("—".to_owned(), "unavailable", theme::MUTED),
    };
    ui.vertical(|ui| {
        widgets::metric(ui, "👁", "Visibility", accent, &value, detail);
    })
    .response
    .on_hover_text("Horizontal visibility reported by ARSO Ljubljana Bežigrad");
}

fn ground_temp_tile(
    ui: &mut egui::Ui,
    ground_temp_c: Option<f32>,
    soil_temp_c: Option<f32>,
) {
    let (value, detail, accent) = match ground_temp_c {
        Some(t) => {
            let status = if t <= 0.0 {
                "ground frost"
            } else if t <= 2.0 {
                "near freezing"
            } else {
                "above freezing"
            };
            let detail = match soil_temp_c {
                Some(soil) => format!("{status}  ·  soil 5 cm: {soil:.1} °C"),
                None => status.to_owned(),
            };
            (format!("{t:.1} °C"), detail, theme::temperature_color(t))
        }
        None => ("—".to_owned(), "unavailable".to_owned(), theme::MUTED),
    };
    ui.vertical(|ui| {
        widgets::metric(ui, "🌱", "Ground (5 cm)", accent, &value, &detail);
    })
    .response
    .on_hover_text(
        "Air temperature 5 cm above ground and soil temperature at 5 cm depth (ARSO Ljubljana Bežigrad)",
    );
}

fn solar_tile(
    ui: &mut egui::Ui,
    solar_rad_wm2: Option<f32>,
    diffuse_rad_wm2: Option<f32>,
) {
    let (value, detail, fraction) = match solar_rad_wm2 {
        Some(w) => {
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
            let detail = match diffuse_rad_wm2 {
                Some(d) if w >= 10.0 => format!("{desc}  ·  diffuse {d:.0} W/m²"),
                _ => desc.to_owned(),
            };
            (format!("{w:.0} W/m²"), detail, Some((w / 1000.0).clamp(0.0, 1.0)))
        }
        None => ("—".to_owned(), "unavailable".to_owned(), None),
    };
    ui.vertical(|ui| {
        widgets::metric(ui, "☀", "Solar radiation", theme::WARM, &value, &detail);
        if let Some(frac) = fraction {
            ui.add_space(4.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_height(6.0)
                    .fill(theme::WARM)
                    .corner_radius(3),
            );
        }
    })
    .response
    .on_hover_text("Global solar irradiance on a horizontal surface (ARSO Ljubljana Bežigrad)");
}

fn humidity_tile(
    ui: &mut egui::Ui,
    data: &StationData,
    is_arso: bool,
    arso_history: Option<&history::History>,
) {
    let value = value_of(data.reading("vlažnost"));
    let detail = data
        .daily_stat("vlaga")
        .or_else(|| arso_history.and_then(|h| h.today_stat("vlaga")))
        .and_then(|s| {
            Some(format!(
                "today {} – {}",
                s.min.as_deref()?,
                s.max.as_deref()?
            ))
        })
        .unwrap_or_else(|| {
            if is_arso {
                "ARSO Bežigrad".to_owned()
            } else {
                String::new()
            }
        });
    widgets::metric(ui, "💧", "Humidity", theme::HUMID, value, &detail);
    if let Some(h) = number(value) {
        ui.add_space(4.0);
        ui.add(
            egui::ProgressBar::new(h / 100.0)
                .desired_height(6.0)
                .fill(theme::HUMID)
                .corner_radius(3),
        );
    }
}

fn precipitation_tile(ui: &mut egui::Ui, data: &StationData) {
    let (title, recent) = if let Some(r) = data.precipitation("padavine v zadnji uri") {
        ("Rain, last hour", r.value.as_str())
    } else if let Some(r) = data.precipitation("padavine v 10 min") {
        ("Rain, last 10 min", r.value.as_str())
    } else {
        ("Rain, last hour", "—")
    };
    let detail = if let Some(r) = data.precipitation("padavine zadnjih 24h") {
        format!("last 24 h: {}", r.value)
    } else if let Some(r) = data.precipitation("padavine zadnjih 12h") {
        format!("last 12 h: {}", r.value)
    } else {
        "last 24 h: —".to_owned()
    };
    widgets::metric(ui, "☔", title, theme::COLD, recent, &detail);
}

fn snow_tile(ui: &mut egui::Ui, data: &StationData) {
    let value = value_of(data.precipitation("višina snežne odeje"));
    let detail = match number(value) {
        Some(cm) if cm > 0.0 => "snow cover",
        Some(_) => "no snow",
        None => "no snow reported",
    };
    widgets::metric(ui, "❄", "Snow depth", theme::SNOW, value, detail);
}

fn daily_stats(ui: &mut egui::Ui, data: &StationData) {
    card_title(ui, "📊", "Today's statistics");
    let col_width = (ui.available_width() / 4.0 - 16.0).max(64.0);
    egui::Grid::new("daily")
        .num_columns(4)
        .striped(true)
        .spacing([16.0, 8.0])
        .min_col_width(col_width)
        .show(ui, |ui| {
            ui.label("");
            for title in ["minimum", "maximum", "average"] {
                caption(ui, title);
            }
            ui.end_row();
            for stat in &data.daily {
                ui.label(RichText::new(english(&stat.label)).color(theme::TEXT));
                for (value, color) in [
                    (&stat.min, theme::COLD),
                    (&stat.max, theme::WARM),
                    (&stat.avg, theme::TEXT),
                ] {
                    match value {
                        Some(v) => ui.label(RichText::new(v).color(color)),
                        None => ui.label(muted("—")),
                    };
                }
                ui.end_row();
            }
        });
}

fn records(ui: &mut egui::Ui, data: &StationData, title: &str) {
    card_title(ui, "🏆", title);
    let col_width = (ui.available_width() / 3.0 - 16.0).max(90.0);
    let date_inline = ui.available_width() > 760.0;
    egui::Grid::new("records")
        .num_columns(3)
        .striped(true)
        .spacing([16.0, 8.0])
        .min_col_width(col_width)
        .show(ui, |ui| {
            ui.label("");
            caption(ui, "minimum");
            caption(ui, "maximum");
            ui.end_row();
            for record in &data.records {
                ui.label(RichText::new(english(&record.label)).color(theme::TEXT));
                for (extreme, color) in [(&record.min, theme::COLD), (&record.max, theme::WARM)] {
                    match extreme {
                        Some(e) => {
                            let show = |ui: &mut egui::Ui| {
                                ui.label(RichText::new(&e.value).color(color).strong());
                                ui.label(muted(&e.when).size(12.0));
                            };
                            if date_inline {
                                ui.horizontal(show);
                            } else {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    show(ui);
                                });
                            }
                        }
                        None => {
                            ui.label(muted("—"));
                        }
                    }
                }
                ui.end_row();
            }
        });
}

/// Opens `url` in a window of its own and hides ours, as closing it would.
fn open_in_window(ctx: &egui::Context, url: &str, has_tray: bool) {
    if !app_window::open(url) {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }
    if has_tray {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}

fn map_card(ui: &mut egui::Ui, map: &Map, has_tray: bool) {
    card_title(ui, "🗺", "Koseze, Ljubljana");
    let width = ui.available_width();
    let (texture, attribution) = match map {
        Map::Ready(texture, attribution) => (texture, attribution),
        Map::Loading(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(muted("Loading the map…"));
            });
            return;
        }
        Map::Failed(e) => {
            ui.label(muted(e.as_str()));
            return;
        }
    };
    let size = texture.size_vec2() * (width / texture.size_vec2().x);
    let image = egui::Image::new((texture.id(), size)).corner_radius(10);
    let response = ui.add(image.sense(Sense::click()));
    widgets::map_marker(ui.painter(), response.rect.center());
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open in Google Maps")
        .clicked()
    {
        open_in_window(ui.ctx(), &map::browser_url(), has_tray);
    }
    ui.label(muted(attribution.as_str()).size(11.0));
}

fn arso_graph_card(ui: &mut egui::Ui, arso_history: &ArsoHistory, which: charts::Preview) {
    if let Some(history) = &arso_history.history {
        if charts::preview(ui, history, which, Some("ARSO Bežigrad")) {
            ui.ctx()
                .data_mut(|d| d.insert_temp(ChartsWindow::request_id(), true));
            ui.ctx().request_repaint();
        }
        return;
    }
    let (icon, title) = match which {
        charts::Preview::Temperature => ("🌡", "Temperature"),
        charts::Preview::Pressure => ("⏲", "Air pressure"),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(17.0).color(theme::ACCENT));
        ui.label(RichText::new(title).size(16.0).strong().color(theme::TEXT));
        ui.add_space(6.0);
        widgets::status_pill(ui, "ARSO Bežigrad", theme::WARM);
    });
    ui.add_space(8.0);
    if arso_history.pending.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(muted("Loading ARSO Bežigrad 24-hour history…"));
        });
    } else if let Some(err) = &arso_history.error {
        ui.label(muted(err.as_str()));
    }
}

fn image_card(ui: &mut egui::Ui, icon: &str, title: &str, path: &str) {
    card_title(ui, icon, title);
    let url = station::image_url(path);
    // Inside a scroll area the available height is not meaningful, so fit by width
    // (all station images are wider than they are tall).
    let image = egui::Image::new(&url)
        .fit_to_exact_size(Vec2::splat(ui.available_width()))
        .corner_radius(10)
        .show_loading_spinner(true);
    let response = ui.add(image.sense(Sense::click()));
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open the last 24 hours as charts")
        .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(ChartsWindow::request_id(), true));
        ui.ctx().request_repaint();
    }
}

/// Tray tooltip, e.g. "Ljubljana Koseze: 8.5 °C / Humidity 87% · wind 0.0 km/h WNW / …".
#[cfg(windows)]
fn tray_summary(data: &StationData, sky: Option<&Sky>, freshness: Freshness) -> String {
    let wind = match data.wind.speed_kmh {
        Some(kmh) => format!(
            "{kmh:.1} km/h {}",
            data.wind
                .direction
                .split_whitespace()
                .next()
                .unwrap_or_default()
        ),
        None => data.wind.speed.clone(),
    };
    let sky = sky.map_or_else(String::new, |sky| format!(" · {}", sky.description));
    let measured = data.last_measurement.replace(" ob ", " at ");
    match freshness {
        Freshness::Fresh => format!(
            "Ljubljana Koseze: {}{sky}\nHumidity {} · wind {wind}\nMeasured {measured}",
            value_of(data.reading("temperatura")),
            value_of(data.reading("vlažnost")),
        ),
        Freshness::Stale(age) => format!(
            "Ljubljana Koseze: no fresh data (was {}){sky}\nLast measurement {measured} ({})",
            value_of(data.reading("temperatura")),
            time::format_age(age),
        ),
        Freshness::Unknown => format!(
            "Ljubljana Koseze: data freshness unknown ({}){sky}\nLast measurement {measured}",
            value_of(data.reading("temperatura")),
        ),
    }
}

/// Tray tooltip when showing ARSO Ljubljana Bežigrad fallback readings.
#[cfg(windows)]
fn tray_fallback_summary(
    arso: &StationData,
    koseze: Option<&StationData>,
    sky: Option<&Sky>,
    now: i64,
) -> String {
    let wind = match arso.wind.speed_kmh {
        Some(kmh) => format!(
            "{kmh:.1} km/h {}",
            arso.wind
                .direction
                .split_whitespace()
                .next()
                .unwrap_or_default()
        ),
        None => arso.wind.speed.clone(),
    };
    let sky = sky.map_or_else(String::new, |sky| format!(" · {}", sky.description));
    let measured = arso.last_measurement.replace(" ob ", " at ");
    let reason = match koseze {
        Some(k) => match k.freshness(now) {
            Freshness::Stale(age) => format!("Koseze last updated {}", time::format_age(age)),
            _ => "Koseze age unknown".to_owned(),
        },
        None => "Koseze unreachable".to_owned(),
    };
    format!(
        "ARSO · Ljubljana Bežigrad: {}{sky}\nHumidity {} · wind {wind}\nMeasured {measured} ({reason})",
        value_of(arso.reading("temperatura")),
        value_of(arso.reading("vlažnost")),
    )
}

fn value_of(reading: Option<&station::Reading>) -> &str {
    reading.map_or("—", |r| r.value.as_str())
}

/// The leading number of a value such as "8.6 °C" or "86%".
fn number(value: &str) -> Option<f32> {
    value
        .split_whitespace()
        .next()?
        .trim_end_matches('%')
        .parse()
        .ok()
}

/// A short plain-English summary, e.g. "Cool and humid".
fn conditions(data: &StationData) -> String {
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

fn beaufort(kmh: f32) -> &'static str {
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

fn direction_name(point: &str) -> &str {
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
fn english(label: &str) -> &str {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_label_on_the_page_has_an_english_name() {
        let data = station::parse(include_str!("../tests/fixtures/koseze.html")).unwrap();
        let labels = data
            .atmosphere
            .iter()
            .chain(&data.precipitation)
            .map(|r| &r.label)
            .chain(data.daily.iter().map(|s| &s.label))
            .chain(data.records.iter().map(|r| &r.label));
        for label in labels {
            assert_ne!(english(label), label, "no translation for {label:?}");
        }
    }

    #[test]
    fn extracts_leading_numbers() {
        assert_eq!(number("8.6 °C"), Some(8.6));
        assert_eq!(number("86%"), Some(86.0));
        assert_eq!(number("—"), None);
    }

    #[test]
    fn summarises_conditions() {
        let data = station::parse(include_str!("../tests/fixtures/koseze.html")).unwrap();
        assert_eq!(conditions(&data), "Cool and humid");
        assert_eq!(beaufort(0.0), "calm");
        assert_eq!(beaufort(25.0), "moderate breeze");
    }

    #[test]
    fn temperature_colors_are_continuous() {
        let a = theme::temperature_color(9.99);
        let b = theme::temperature_color(10.01);
        assert!(a.r().abs_diff(b.r()) < 3 && a.g().abs_diff(b.g()) < 3);
    }

    #[test]
    fn selects_arso_fallback_only_when_koseze_is_unavailable_or_stale() {
        let now = 1_800_000_000;
        let sample = |measured_at| StationData {
            last_measurement: "03.12.2026 ob 15:10".to_owned(),
            measured_at: Some(measured_at),
            atmosphere: Vec::new(),
            wind: station::Wind {
                speed: String::new(),
                speed_kmh: None,
                gust_kmh: None,
                direction: String::new(),
                direction_deg: None,
            },
            precipitation: Vec::new(),
            daily: Vec::new(),
            records: Vec::new(),
        };
        let fresh_koseze = sample(now - 60);
        let stale_koseze = sample(now - station::STALE_AFTER - 60);
        let fresh_arso = sample(now - 600);
        let stale_arso = sample(now - sky::STALE_AFTER - 60);

        assert!(matches!(
            select_active_data(Some(&fresh_koseze), Some(&fresh_arso), false, now),
            Some(ActiveData::Koseze(_))
        ));
        assert!(matches!(
            select_active_data(Some(&stale_koseze), Some(&fresh_arso), false, now),
            Some(ActiveData::ArsoFallback { koseze: Some(_), .. })
        ));
        assert!(matches!(
            select_active_data(None, Some(&fresh_arso), true, now),
            Some(ActiveData::ArsoFallback { koseze: None, .. })
        ));
        assert!(select_active_data(None, Some(&fresh_arso), false, now).is_none());
        assert!(matches!(
            select_active_data(Some(&stale_koseze), Some(&stale_arso), false, now),
            Some(ActiveData::StaleKoseze(_, Freshness::Stale(_)))
        ));
        assert!(matches!(
            select_active_data(Some(&stale_koseze), None, false, now),
            Some(ActiveData::StaleKoseze(_, Freshness::Stale(_)))
        ));
    }
}
