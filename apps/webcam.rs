//! Live 360° directional sky camera from ARSO Ljubljana Bežigrad (8 compass views
//! updated every 10 minutes), shown on a dashboard card and in a full-size viewer window.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, ColorImage, Key, Margin, RichText, Sense, Stroke, TextureFilter, TextureHandle,
    TextureOptions, Vec2,
};

use crate::sky::WebcamFeed;
use crate::theme;
use crate::widgets::muted;

/// Clockwise compass directions offered by the ARSO Ljubljana Bežigrad rooftop camera.
const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
/// Default to West (looking toward Koseze and Rožnik).
const DEFAULT_DIRECTION: usize = 6;
/// Time each direction stays visible during 360° auto-pan.
const AUTO_PAN_STEP: Duration = Duration::from_millis(2500);
/// Wait before retrying a failed webcam download.
const RETRY_DELAY: Duration = Duration::from_secs(30);
const SMOOTH: TextureOptions = TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));

pub struct Webcam {
    feeds: HashMap<String, WebcamFeed>,
    selected: usize,
    auto_pan: bool,
    pan_since: Instant,
    textures: HashMap<String, TextureHandle>,
    /// Last displayed texture, kept visible while a newly chosen direction downloads.
    last_shown: Option<TextureHandle>,
    pending: Option<(String, Receiver<Result<ColorImage, String>>)>,
    failed: HashMap<String, Instant>,
    error: Option<String>,
}

impl Webcam {
    pub fn new() -> Self {
        Self {
            feeds: HashMap::new(),
            selected: DEFAULT_DIRECTION,
            auto_pan: false,
            pan_since: Instant::now(),
            textures: HashMap::new(),
            last_shown: None,
            pending: None,
            failed: HashMap::new(),
            error: None,
        }
    }

    /// Set for a frame when the user clicks the dashboard card to enlarge the camera.
    pub fn request_id() -> egui::Id {
        egui::Id::unique("open-webcam")
    }

    /// Updates the available directional URLs from the latest ARSO observation XML.
    pub fn set_feeds(&mut self, incoming: Vec<WebcamFeed>) {
        if incoming.is_empty() {
            return;
        }
        let valid_urls: HashSet<&str> = incoming.iter().map(|f| f.url.as_str()).collect();
        self.textures.retain(|url, _| valid_urls.contains(url.as_str()));
        self.failed.retain(|url, _| valid_urls.contains(url.as_str()));
        self.feeds.clear();
        for feed in incoming {
            self.feeds.insert(feed.direction.clone(), feed);
        }
        self.error = None;
    }

    /// Receives finished downloads, advances 360° auto-pan, and queues missing images.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some((url, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(image)) => {
                    let url = url.clone();
                    let texture = ctx.load_texture(format!("webcam-{url}"), image, SMOOTH);
                    self.last_shown = Some(texture.clone());
                    self.textures.insert(url.clone(), texture);
                    self.failed.remove(&url);
                    self.error = None;
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    let url = url.clone();
                    self.failed.insert(url, Instant::now());
                    self.error = Some(e);
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    let url = url.clone();
                    self.failed.insert(url, Instant::now());
                    self.error = Some("webcam download stopped unexpectedly".into());
                    self.pending = None;
                }
            }
        }

        if self.auto_pan && !self.feeds.is_empty() {
            let current_ready = self
                .current_feed()
                .is_some_and(|f| self.textures.contains_key(&f.url));
            if current_ready {
                let elapsed = self.pan_since.elapsed();
                if elapsed >= AUTO_PAN_STEP {
                    self.step(1);
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(AUTO_PAN_STEP - elapsed);
                }
            }
        }

        // Fetch the selected direction first; if already cached and auto-panning, prefetch next.
        if self.pending.is_none() {
            let wanted = self
                .current_feed()
                .map(|f| f.url.clone())
                .filter(|u| !self.textures.contains_key(u) && self.can_try(u))
                .or_else(|| {
                    self.auto_pan
                        .then(|| self.feed_at((self.selected + 1) % DIRECTIONS.len()))
                        .flatten()
                        .map(|f| f.url.clone())
                        .filter(|u| !self.textures.contains_key(u) && self.can_try(u))
                });
            if let Some(url) = wanted {
                self.start_download(url, ctx);
            }
        }
    }

    pub fn card(&mut self, ui: &mut egui::Ui) {
        let dir = DIRECTIONS[self.selected];
        let captured = self
            .current_feed()
            .map(|f| f.captured.clone())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            ui.label(RichText::new("📷").size(17.0).color(theme::ACCENT));
            ui.label(
                RichText::new("Live sky cam")
                    .size(16.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let pan_label = if self.auto_pan { "⏸ 360°" } else { "▶ 360°" };
                let btn = egui::Button::new(
                    RichText::new(pan_label)
                        .size(11.5)
                        .color(if self.auto_pan {
                            theme::ACCENT
                        } else {
                            theme::MUTED
                        }),
                )
                .fill(theme::CARD_STROKE.gamma_multiply(0.35))
                .corner_radius(6);
                if ui
                    .add(btn)
                    .on_hover_text("Automatically pan across all 8 compass directions")
                    .clicked()
                {
                    self.auto_pan = !self.auto_pan;
                    self.pan_since = Instant::now();
                }
                if !captured.is_empty() {
                    ui.label(muted(format!("{dir} · {captured}")).size(11.5));
                }
            });
        });
        ui.add_space(6.0);

        let width = ui.available_width();
        let height = (width * 0.62).clamp(150.0, 260.0);
        let size = Vec2::new(width, height);

        if let Some(texture) = self.display_texture() {
            let image = egui::Image::new((texture.id(), size))
                .maintain_aspect_ratio(false)
                .corner_radius(10);
            let response = ui.add(image.sense(Sense::click()));
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Click to open full-size 360° live sky cam")
                .clicked()
            {
                ui.ctx().data_mut(|d| d.insert_temp(Self::request_id(), true));
                ui.ctx().request_repaint();
            }
        } else if let Some(err) = &self.error {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(rect, 10.0, theme::BG);
            ui.put(rect, egui::Label::new(muted(err.as_str()).size(12.0)));
        } else {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect_filled(rect, 10.0, theme::BG);
            ui.put(
                rect,
                egui::Label::new(muted("Loading live sky cam…").size(12.5)),
            );
        }

        ui.add_space(6.0);
        self.direction_strip(ui, true);
        ui.add_space(2.0);
        ui.label(muted(format!("{} · ARSO Bežigrad · click to enlarge", view_hint(dir))).size(11.0));
    }

    pub fn window(&mut self, ui: &mut egui::Ui) {
        if ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
            self.auto_pan = false;
            self.step(-1);
        }
        if ui.input(|i| i.key_pressed(Key::ArrowRight)) {
            self.auto_pan = false;
            self.step(1);
        }
        if ui.input(|i| i.key_pressed(Key::Space)) {
            self.auto_pan = !self.auto_pan;
            self.pan_since = Instant::now();
        }

        let dir = DIRECTIONS[self.selected];
        let captured = self
            .current_feed()
            .map(|f| f.captured.clone())
            .unwrap_or_default();

        egui::Frame::new()
            .fill(theme::BG)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("📷").size(18.0).color(theme::ACCENT));
                    ui.label(
                        RichText::new(format!("Ljubljana Bežigrad — Looking {}", view_hint(dir)))
                            .size(16.0)
                            .strong()
                            .color(theme::TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !captured.is_empty() {
                            ui.label(muted(format!("ARSO · {captured}")).size(12.5));
                        }
                    });
                });
                ui.add_space(10.0);

                let controls_height = 52.0;
                let avail = Vec2::new(
                    ui.available_width(),
                    (ui.available_height() - controls_height).max(200.0),
                );
                let aspect = 4.0 / 3.0;
                let img_size = if avail.x / avail.y > aspect {
                    Vec2::new(avail.y * aspect, avail.y)
                } else {
                    Vec2::new(avail.x, avail.x / aspect)
                };

                ui.vertical_centered(|ui| {
                    if let Some(texture) = self.display_texture() {
                        ui.add(
                            egui::Image::new((texture.id(), img_size))
                                .corner_radius(10),
                        );
                    } else if let Some(err) = &self.error {
                        ui.label(muted(err.as_str()));
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(muted("Loading live sky cam…"));
                        });
                    }
                });

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("◀").on_hover_text("Previous direction (Left arrow)").clicked() {
                        self.auto_pan = false;
                        self.step(-1);
                    }
                    self.direction_strip(ui, false);
                    if ui.button("▶").on_hover_text("Next direction (Right arrow)").clicked() {
                        self.auto_pan = false;
                        self.step(1);
                    }
                    ui.add_space(8.0);
                    let pan_text = if self.auto_pan {
                        "⏸ Pause 360°"
                    } else {
                        "▶ Auto-pan 360°"
                    };
                    if ui.button(pan_text).on_hover_text("Space to toggle").clicked() {
                        self.auto_pan = !self.auto_pan;
                        self.pan_since = Instant::now();
                    }
                    if self.pending.is_some() {
                        ui.spinner();
                    }
                });
            });
    }

    fn direction_strip(&mut self, ui: &mut egui::Ui, compact: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 3.0 } else { 5.0 };
            for (idx, dir) in DIRECTIONS.iter().enumerate() {
                let active = idx == self.selected;
                let available = self.feeds.contains_key(*dir);
                let text = RichText::new(*dir)
                    .size(if compact { 11.0 } else { 12.5 })
                    .color(if active {
                        theme::BG
                    } else if available {
                        theme::TEXT
                    } else {
                        theme::MUTED
                    });
                let fill = if active {
                    theme::ACCENT
                } else {
                    theme::CARD_STROKE.gamma_multiply(0.35)
                };
                let btn = egui::Button::new(text)
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(5)
                    .min_size(Vec2::new(if compact { 26.0 } else { 36.0 }, if compact { 20.0 } else { 24.0 }));
                if ui
                    .add_enabled(available || active, btn)
                    .on_hover_text(view_hint(dir))
                    .clicked()
                {
                    self.selected = idx;
                    self.pan_since = Instant::now();
                }
            }
        });
    }

    fn step(&mut self, delta: isize) {
        let len = DIRECTIONS.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
        self.pan_since = Instant::now();
    }

    fn current_feed(&self) -> Option<&WebcamFeed> {
        self.feed_at(self.selected)
    }

    fn feed_at(&self, idx: usize) -> Option<&WebcamFeed> {
        self.feeds.get(DIRECTIONS[idx])
    }

    fn display_texture(&self) -> Option<TextureHandle> {
        self.current_feed()
            .and_then(|f| self.textures.get(&f.url).cloned())
            .or_else(|| self.last_shown.clone())
    }

    fn can_try(&self, url: &str) -> bool {
        self.failed
            .get(url)
            .is_none_or(|at| at.elapsed() >= RETRY_DELAY)
    }

    fn start_download(&mut self, url: String, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let fetch_url = url.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(download_image(&fetch_url));
            ctx.request_repaint();
        });
        self.pending = Some((url, rx));
    }
}

fn download_image(url: &str) -> Result<ColorImage, String> {
    let bytes = ureq::get(url)
        .header(
            "User-Agent",
            concat!("meteocraft/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .and_then(|mut r| r.body_mut().read_to_vec())
        .map_err(|e| format!("could not load webcam: {e}"))?;
    let rgba = image::load_from_memory(&bytes)
        .map_err(|e| format!("could not decode webcam image: {e}"))?
        .to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn view_hint(dir: &str) -> &'static str {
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
