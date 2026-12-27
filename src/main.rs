#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod lang;
mod analysis;
#[cfg(test)]
mod bench;
mod catalog;
mod ingest;
mod mine;
mod scene;
mod store;
mod timeline;

use eframe::egui;
use std::sync::mpsc;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("embedded icon"),
            )
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([460.0, 320.0])
            .with_resizable(true),
        ..Default::default()
    };
    eframe::run_native(
        "Hiposantr",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// What a clustering result depends on. The cursor only matters through Mc and b.
#[derive(Clone, Debug, PartialEq)]
struct ClusterKey {
    generation: u64,
    range: std::ops::Range<usize>,
    mag_type: String,
    mc: i32,
    b: f64,
}

/// Event indices of the analysed sample and their labels.
struct ClusterResult {
    sample: Vec<usize>,
    labels: mine::Clusters,
}

/// Mc and b held fixed while the cursor moves.
struct Lock {
    generation: u64,
    start: usize,
    mag_type: String,
    mc: i32,
    b: mine::BValue,
    cursor: i64,
}

/// Colours currently on the GPU.
#[derive(Clone, Debug, PartialEq)]
enum Paint {
    Depth,
    Waiting,
    Clusters(ClusterKey, f64),
}

type ErrorKey = (u64, std::ops::Range<usize>, String);

const CLUSTERED: [u8; 3] = [0x56, 0xB4, 0xE9];
const BACKGROUND: [u8; 3] = [0x99, 0x99, 0x99];
const EXCLUDED: [u8; 3] = [0x40, 0x48, 0x52];

struct App {
    commands: mpsc::Sender<catalog::Command>,
    messages: mpsc::Receiver<catalog::Message>,
    progress: Option<store::Progress>,
    cut: Option<i64>,
    cuts: Vec<i64>,
    exported: Option<Result<std::path::PathBuf, String>>,
    error: Option<String>,
    /// Sorted by origin time.
    events: Vec<ingest::Event>,
    /// The few events marked on the timeline.
    large: Vec<ingest::Event>,
    timeline: timeline::Timeline,
    selected: Option<usize>,
    history: Option<catalog::History>,
    mag_type: String,
    /// Counted once per catalog: doing it every frame took 20 ms for 250k events.
    types: std::collections::BTreeMap<String, usize>,
    /// Changes whenever `events` is replaced.
    generation: u64,
    mc_error: analysis::Worker<ErrorKey, (Option<f64>, usize)>,
    clusters: analysis::Worker<ClusterKey, ClusterResult>,
    lock: Option<Lock>,
    by_cluster: bool,
    paint: Paint,
    scene: scene::Scene,
    camera: scene::Camera,
    home: scene::Camera,
    auto_frame: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        lang::load();
        let state = cc.wgpu_render_state.clone().expect("wgpu renderer");
        Self::with(&cc.egui_ctx, state, catalog::start(&cc.egui_ctx))
    }

    fn with(
        ctx: &egui::Context,
        state: eframe::egui_wgpu::RenderState,
        (commands, messages): (
            mpsc::Sender<catalog::Command>,
            mpsc::Receiver<catalog::Message>,
        ),
    ) -> Self {
        ctx.set_visuals(egui::Visuals::dark());
        Self {
            commands,
            messages,
            progress: None,
            cut: None,
            cuts: Vec::new(),
            exported: None,
            error: None,
            events: Vec::new(),
            large: Vec::new(),
            timeline: timeline::Timeline::new(catalog::now_ms()),
            selected: None,
            history: None,
            mag_type: String::new(),
            types: Default::default(),
            generation: 0,
            mc_error: analysis::Worker::new(ctx),
            clusters: analysis::Worker::new(ctx),
            lock: None,
            by_cluster: false,
            paint: Paint::Waiting,
            scene: scene::Scene::new(state),
            camera: scene::Camera::default(),
            home: scene::Camera::default(),
            auto_frame: true,
        }
    }

    fn poll_catalog(&mut self, ctx: &egui::Context) {
        match self.messages.try_recv() {
            Ok(Ok(snapshot)) => {
                ctx.request_repaint();
                self.progress = Some(snapshot.progress);
                self.cut = snapshot.cut;
                self.cuts = snapshot.cuts;
                if snapshot.exported.is_some() {
                    self.exported = snapshot.exported;
                }
                if snapshot.history.is_some() {
                    self.history = snapshot.history;
                }
                if let Some(events) = snapshot.events {
                    let id = self.selected.map(|i| self.events[i].id.clone());
                    self.home = scene::Camera::frame(&events);
                    if self.auto_frame {
                        self.camera = self.home;
                    }
                    let large = events.iter().filter(|e| timeline::is_large(e));
                    self.large = large.cloned().collect();
                    self.events = events;
                    self.generation += 1;
                    self.paint = Paint::Waiting;
                    self.repaint(Paint::Depth, |_| None);
                    self.types = self.type_counts();
                    if !self.types.contains_key(&self.mag_type) {
                        let most = self.types.iter().max_by_key(|(_, count)| **count);
                        self.mag_type = most.map(|(name, _)| name.clone()).unwrap_or_default();
                    }
                    self.select(id.and_then(|id| self.events.iter().position(|e| e.id == id)));
                }
            }
            Ok(Err(err)) => self.error = Some(err),
            Err(mpsc::TryRecvError::Disconnected) if self.error.is_none() => {
                self.error = Some(t!("Katalog işçisi durdu", "The catalog worker stopped"))
            }
            Err(_) => {}
        }
    }
}

impl App {
    fn select(&mut self, selected: Option<usize>) {
        self.selected = selected;
        self.history = None;
        if let Some(i) = selected {
            let id = self.events[i].id.clone();
            let _ = self.commands.send(catalog::Command::History(id));
        }
    }

    /// Magnitude types as the source names them, ignoring case only. Types are never converted.
    fn type_counts(&self) -> std::collections::BTreeMap<String, usize> {
        let mut counts = std::collections::BTreeMap::new();
        for name in self.events.iter().filter_map(|e| e.mag_type.as_deref()) {
            *counts.entry(name.to_lowercase()).or_insert(0) += 1;
        }
        counts
    }

    /// Uploads colours only when they change. `label` gives an event's cluster state.
    fn repaint(&mut self, paint: Paint, label: impl Fn(usize) -> Option<bool>) {
        if paint == self.paint {
            return;
        }
        let events = &self.events;
        self.scene.set_events(events, |i| {
            if paint == Paint::Depth {
                return scene::depth_color(events[i].depth_km.unwrap_or_default());
            }
            let [r, g, b] = match label(i) {
                Some(true) => CLUSTERED,
                Some(false) => BACKGROUND,
                None => EXCLUDED,
            };
            [r, g, b, 255].map(|c| f32::from(c) / 255.0)
        });
        self.paint = paint;
    }

    fn selection_panel(&self, ui: &mut egui::Ui) {
        ui.heading(t!("Seçili deprem", "Selected earthquake"));
        let Some(event) = self.selected.map(|i| &self.events[i]) else {
            ui.label(t!(
                "Sahnede bir depreme tıklayın.",
                "Click an earthquake in the scene."
            ));
            return;
        };
        let depth = |event: &ingest::Event| {
            event
                .depth_km
                .map_or_else(|| t!("bilinmiyor", "unknown"), |d| format!("{d} km"))
        };
        let magnitude = |event: &ingest::Event| {
            event.magnitude.map_or_else(
                || t!("M bilinmiyor", "M unknown"),
                |m| match event.mag_type.as_deref() {
                    Some(name) => format!("M{m} ({name})"),
                    None => t!("M{m} (türü yok)", "M{m} (no type)"),
                },
            )
        };
        ui.strong(magnitude(event));
        ui.label(format!("{} UTC", &catalog::utc(event.origin_time_ms)[..19]));
        ui.label(t!(
            "{:.4}°K, {:.4}°D",
            "{:.4}°N, {:.4}°E",
            event.latitude,
            event.longitude
        ));
        ui.label(t!("Derinlik: {}", "Depth: {}", depth(event)));
        ui.small(t!("USGS verisi derinliğin sabit atanıp atanmadığını belirtmez, bu değer sabit atanmış olabilir.", "USGS data does not say whether a depth was fixed, so this value may have been assigned."));
        ui.hyperlink_to(
            format!("USGS · {}", event.id),
            format!(
                "https://earthquake.usgs.gov/earthquakes/eventpage/{}",
                event.id
            ),
        );
        match &self.history {
            Some((id, rows)) if *id == event.id => {
                ui.label(t!(
                    "Kayıt geçmişi: {} sürüm",
                    "Record history: {} versions",
                    rows.len()
                ));
                for (recorded, old) in rows {
                    ui.small(format!(
                        "{} · {} · {}",
                        &catalog::utc(*recorded)[..10],
                        magnitude(old),
                        depth(old)
                    ));
                }
            }
            _ => {
                ui.label(t!("Kayıt geçmişi yükleniyor…", "Loading record history…"));
            }
        }
    }

    fn analysis_panel(&mut self, ui: &mut egui::Ui, range: std::ops::Range<usize>) {
        ui.heading(t!(
            "Tamlık büyüklüğü (Mc)",
            "Magnitude of completeness (Mc)"
        ));
        egui::ComboBox::from_label(t!("Büyüklük türü", "Magnitude type"))
            .selected_text(&self.mag_type)
            .show_ui(ui, |ui| {
                for (name, count) in &self.types {
                    let text = format!("{name} ({count})");
                    ui.selectable_value(&mut self.mag_type, name.clone(), text);
                }
            });
        let mag_type = self.mag_type.clone();
        let of_type = |e: &ingest::Event| {
            let name = e.mag_type.as_deref();
            let same = name.is_some_and(|name| name.eq_ignore_ascii_case(&mag_type));
            e.magnitude.filter(|_| same)
        };
        // Counting is linear, so Mc and b always belong to the cursor on screen.
        let result = mine::completeness(self.events[range.clone()].iter().filter_map(of_type));
        ui.label(t!(
            "N: {} · Türü farklı veya bilinmeyen: {}",
            "N: {} · Other or unknown type: {}",
            result.n,
            range.len() - result.n
        ));
        let mc = match result.mc {
            mine::Mc::Insufficient => {
                ui.strong(t!("yetersiz veri", "not enough data"));
                None
            }
            mine::Mc::Unstable => {
                ui.strong(t!(
                    "belirsiz (b kararlı değil)",
                    "undetermined (b is not stable)"
                ));
                None
            }
            mine::Mc::Value { mc, method } => {
                let key = (self.generation, range.clone(), mag_type.clone());
                let bins = &result.bins;
                let error = self.mc_error.get(ui.ctx(), &key, || {
                    let bins = bins.clone();
                    Box::new(move |cancelled| mine::mc_error(&bins, cancelled))
                });
                let error = match error {
                    Some((Some(error), valid)) if *valid < 300 => {
                        t!(
                            "± {error:.2} ({valid}/300 örneklemde bulundu)",
                            "± {error:.2} (found in {valid} of 300 samples)"
                        )
                    }
                    Some((Some(error), _)) => format!("± {error:.2}"),
                    Some((None, _)) => t!("(hata payı belirsiz)", "(uncertainty unknown)"),
                    None => t!("± hesaplanıyor…", "± calculating…"),
                };
                let method = if lang::english() {
                    method.replace(',', ".")
                } else {
                    method.into()
                };
                ui.strong(format!("Mc = {mc:.1} {error} · {method}"));
                Some((mc * 10.0).round() as i32)
            }
        };
        let magnitude = |bin: i32| format!("M{:.1}", f64::from(bin) / 10.0);
        histogram(ui, &result.bins, mc.map(|mc| mc as f32), magnitude);
        ui.small(t!("Sarı çizgi Mc. Bütün kutu ve başlangıçtan imlece kadar olan süre için. Uzun aralıklarda yanıltabilir, çünkü eski yıllarda küçük depremlerin çoğu kaydedilmemiştir.", "The yellow line is Mc, for the whole box and the time from the start to the cursor. It can mislead over long periods, because most small earthquakes went unrecorded in early years."));

        ui.separator();
        ui.heading(t!("b-değeri", "b-value"));
        let current = mc
            .and_then(|mc| mine::b_value(&result.bins, mc).map(|b| (mc, b)))
            .filter(|(_, b)| b.class().is_some());
        match (current, mc) {
            (Some((_, b)), _) => {
                ui.strong(format!("b = {:.2} ± {:.2}", b.b, b.sigma));
                let class = match b.class() {
                    Some(mine::Class::High) => t!("yüksek kesinlik", "high precision"),
                    Some(mine::Class::Standard) => t!("standart", "standard"),
                    _ => t!("kaba tarama", "rough estimate"),
                };
                ui.label(format!("M≥Mc: N = {} · {class}", b.n));
            }
            (None, Some(_)) => {
                ui.strong(t!(
                    "yetersiz veri (Mc üzerinde 50'den az deprem)",
                    "not enough data (fewer than 50 earthquakes above Mc)"
                ));
            }
            (None, None) => {
                ui.strong(t!("Mc olmadan hesaplanmaz", "needs Mc"));
            }
        }

        ui.separator();
        ui.heading(t!("Kümeler", "Clusters"));
        if self.lock.as_ref().is_some_and(|lock| {
            (lock.generation, lock.start, &lock.mag_type)
                != (self.generation, range.start, &self.mag_type)
        }) {
            self.lock = None;
        }
        let cursor = self.timeline.window().1;
        let mut locked = self.lock.is_some();
        let enabled = locked || current.is_some();
        let toggle = egui::Checkbox::new(&mut locked, t!("Mc ve b'yi kilitle", "Lock Mc and b"));
        if ui
            .add_enabled(enabled, toggle)
            .on_hover_text(t!(
                "Oynatırken kümelerin her karede güncellenmesini sağlar",
                "Lets the clusters update on every frame during playback"
            ))
            .changed()
        {
            self.lock = current.filter(|_| locked).map(|(mc, b)| Lock {
                generation: self.generation,
                start: range.start,
                mag_type: mag_type.clone(),
                mc,
                b,
                cursor,
            });
        }
        if let Some(lock) = &self.lock {
            ui.small(t!(
                "Kilitli: Mc {:.1}, b {:.2} ± {:.2} (N = {}), {} imlecinden{}",
                "Locked: Mc {:.1}, b {:.2} ± {:.2} (N = {}), from the cursor at {}{}",
                f64::from(lock.mc) / 10.0,
                lock.b.b,
                lock.b.sigma,
                lock.b.n,
                &catalog::utc(lock.cursor)[..10],
                if lock.cursor > cursor {
                    t!(
                        ". Bu değerlerde şimdiki imleçten sonraki depremler de var.",
                        ". These values include earthquakes after the current cursor."
                    )
                } else {
                    String::new()
                }
            ));
        }
        ui.checkbox(
            &mut self.by_cluster,
            t!(
                "Sahneyi kümelere göre renklendir",
                "Color the scene by cluster"
            ),
        );
        let hidden = if self.by_cluster {
            Paint::Waiting
        } else {
            Paint::Depth
        };
        let fixed = self.lock.as_ref().map(|lock| (lock.mc, lock.b)).or(current);
        let Some((mc, b)) = fixed else {
            ui.strong(t!(
                "yetersiz veri (b olmadan hesaplanmaz)",
                "not enough data (needs b)"
            ));
            self.repaint(hidden, |_| None);
            return;
        };
        let key = ClusterKey {
            generation: self.generation,
            range: timeline::range(&self.events, self.timeline.bounds()),
            mag_type: mag_type.clone(),
            mc,
            b: b.b,
        };
        let events = &self.events;
        let result = self.clusters.get(ui.ctx(), &key, || {
            // The whole range is labelled once; the cursor then only takes a prefix.
            let (sample, quakes): (Vec<usize>, Vec<mine::Quake>) = key
                .range
                .clone()
                .filter_map(|i| {
                    let event = &events[i];
                    let mag = of_type(event).filter(|m| (m * 10.0 + 0.5).floor() as i32 >= mc)?;
                    let [x, y, _] = scene::local(event.longitude, event.latitude, 0.0);
                    let year = event.origin_time_ms as f64 / 31_557_600_000.0;
                    Some((i, mine::Quake { year, x, y, mag }))
                })
                .unzip();
            Box::new(move |cancelled| {
                let labels = mine::clusters(&quakes, b.b, cancelled)?;
                Some(ClusterResult { sample, labels })
            })
        });
        let Some(ClusterResult { sample, labels }) = result else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t!("hesaplanıyor…", "calculating…"));
            });
            self.repaint(hidden, |_| None);
            return;
        };
        let n = sample.partition_point(|&i| i < range.end);
        let nearest = &labels.nearest[..n];
        let etas = || nearest.iter().flatten().map(|(_, eta)| *eta);
        let Some(limit) = mine::threshold(etas()) else {
            ui.strong(t!(
                "çukur belirsiz, kümeleme yapılmadı",
                "no clear valley, not clustered"
            ));
            self.repaint(hidden, |_| None);
            return;
        };
        let clustered: Vec<bool> = nearest
            .iter()
            .map(|n| n.is_some_and(|(_, eta)| eta < limit))
            .collect();
        let count = |zbz: bool, gk: bool| {
            let pairs = clustered.iter().zip(&labels.gk[..n]);
            pairs
                .filter(|(a, b)| (**a, b.is_some()) == (zbz, gk))
                .count()
        };
        let (both, only_zbz, only_gk) = (count(true, true), count(true, false), count(false, true));
        ui.label(t!(
            "ZBZ: {} kümelenmiş, {} arka plan",
            "ZBZ: {} clustered, {} background",
            both + only_zbz,
            n - both - only_zbz
        ));
        ui.label(t!(
            "GK: {} kümelenmiş, {} arka plan",
            "GK: {} clustered, {} background",
            both + only_gk,
            n - both - only_gk
        ));
        ui.label(t!(
            "Yalnız ZBZ: {only_zbz} · Yalnız GK: {only_gk} · N = {n}",
            "Only ZBZ: {only_zbz} · Only GK: {only_gk} · N = {n}"
        ));
        histogram(
            ui,
            &mine::eta_bins(etas()),
            Some(limit as f32 * 2.0),
            |bin| format!("log10 η {:.1}", f64::from(bin) / 2.0),
        );
        ui.small(t!(
            "Sarı çizgi eşik (log10 η₀ = {limit:.2}), solundakiler kümelenmiş sayılır. Sentetik testlerde depremlerin yaklaşık %75-90'ı doğru ayrıldı.",
            "The yellow line is the threshold (log10 η₀ = {limit:.2}); earthquakes to its left count as clustered. In synthetic tests about 75-90% of earthquakes were separated correctly."
        ));
        if let Some(i) = self
            .selected
            .and_then(|i| sample[..n].binary_search(&i).ok())
        {
            let state = if clustered[i] {
                t!("kümelenmiş", "clustered")
            } else {
                t!("arka plan", "background")
            };
            ui.label(t!(
                "Seçili deprem (ZBZ): {state}",
                "Selected earthquake (ZBZ): {state}"
            ));
            if let Some((parent, _)) = nearest[i] {
                ui.small(t!(
                    "En yakın önceki deprem: {}",
                    "Nearest earlier earthquake: {}",
                    events[sample[parent]].id
                ));
            }
        }
        // Labels beyond the cursor are not drawn, so only a new threshold or key repaints.
        if self.by_cluster {
            let states: std::collections::HashMap<usize, bool> = sample
                .iter()
                .zip(&labels.nearest)
                .map(|(&i, n)| (i, n.is_some_and(|(_, eta)| eta < limit)))
                .collect();
            self.repaint(Paint::Clusters(key, limit), |i| states.get(&i).copied());
        } else {
            self.repaint(Paint::Depth, |_| None);
        }
    }
}

/// Bars for integer bins with an optional marker at a bin's left edge.
fn histogram(
    ui: &mut egui::Ui,
    bins: &std::collections::BTreeMap<i32, usize>,
    line: Option<f32>,
    name: impl Fn(i32) -> String,
) {
    let (Some((&low, _)), Some((&high, _))) = (bins.first_key_value(), bins.last_key_value())
    else {
        return;
    };
    let size = egui::vec2(ui.available_width(), 70.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let width = rect.width() / (high - low + 1) as f32;
    let peak = *bins.values().max().unwrap_or(&1) as f32;
    let left = |bin: f32| rect.left() + (bin - low as f32) * width;
    let [r, g, b] = CLUSTERED;
    for (&bin, &count) in bins {
        let height = (rect.height() * count as f32 / peak).max(1.0);
        let bar = egui::Rect::from_min_max(
            egui::pos2(left(bin as f32), rect.bottom() - height),
            egui::pos2(left(bin as f32) + (width - 1.0).max(1.0), rect.bottom()),
        );
        ui.painter()
            .rect_filled(bar, 0.0, egui::Color32::from_rgb(r, g, b));
    }
    if let Some(line) = line {
        let stroke = egui::Stroke::new(1.5_f32, timeline::MARK);
        ui.painter().vline(left(line), rect.y_range(), stroke);
    }
    ui.small(format!("{} – {}", name(low), name(high)));
    if let Some(at) = response.hover_pos() {
        let bin = low + ((at.x - rect.left()) / width) as i32;
        let count = bins.get(&bin).copied().unwrap_or(0);
        response.on_hover_text(t!(
            "{}: {count} deprem",
            "{}: {count} earthquakes",
            name(bin)
        ));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_catalog(ctx);
        if !ctx.wants_keyboard_input() {
            let pressed = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if pressed(egui::Key::Space) {
                self.timeline.toggle();
            }
            if pressed(egui::Key::Escape) {
                self.select(None);
            }
        }
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Hiposantr");
                let other = if lang::english() { "Türkçe" } else { "English" };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(other).clicked() {
                        lang::set(!lang::english());
                        lang::save();
                    }
                });
            });
            ui.label(t!("Gözlem ve geçmiş katalog inceleme aracıdır; deprem tahmini yapmaz.", "A tool for exploring observations and past catalogs; it does not predict earthquakes."));
            ui.separator();
            ui.hyperlink_to(
                t!("USGS · 1900–tur başlangıcı UTC · 35–43°K, 25–46°D", "USGS · 1900–start of run UTC · 35–43°N, 25–46°E"),
                ingest::USGS,
            );
            if let Some(progress) = &self.progress {
                let wait_ms = progress.retry_at.saturating_sub(catalog::now_ms()).max(0);
                ui.horizontal_wrapped(|ui| {
                    let status = match progress.status.as_str() {
                        "complete" => t!("Yerel katalog hazır / Çevrimdışı", "Local catalog ready / Offline"),
                        "paused" => t!("Duraklatıldı / Çevrimdışı", "Paused / Offline"),
                        _ if wait_ms > 0 => t!("Bağlantı bekleniyor / Yerel katalog", "Waiting for connection / Local catalog"),
                        _ => t!("İndiriliyor", "Downloading"),
                    };
                    ui.label(status);
                    ui.add(
                        egui::ProgressBar::new(progress.done as f32 / progress.total.max(1) as f32)
                            .text(t!(
                                "{}/{} dilim · {} kayıt",
                                "{}/{} slices · {} records",
                                progress.done, progress.total, progress.rows
                            )),
                    );
                    if progress.status == "running" && ui.button(t!("Duraklat", "Pause")).clicked() {
                        let _ = self.commands.send(catalog::Command::Pause);
                    }
                    if progress.status == "paused" && ui.button(t!("Sürdür / Yeniden dene", "Resume / Try again")).clicked()
                    {
                        let _ = self.commands.send(catalog::Command::Resume);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(progress.status == "complete", egui::Button::new(t!("Yenile", "Refresh")))
                        .clicked()
                    {
                        let _ = self.commands.send(catalog::Command::Refresh);
                    }
                    let name = |cut: Option<i64>| cut.map_or_else(|| t!("Son", "Latest"), catalog::utc);
                    let mut selected = self.cut;
                    egui::ComboBox::from_label(t!("Bilgi kesiti", "Knowledge cut"))
                        .width(200.0)
                        .selected_text(name(selected))
                        .show_ui(ui, |ui| {
                            for cut in
                                std::iter::once(None).chain(self.cuts.iter().copied().map(Some))
                            {
                                ui.selectable_value(&mut selected, cut, name(cut));
                            }
                        });
                    if selected != self.cut {
                        let _ = self.commands.send(catalog::Command::Cut(selected));
                    }
                    if ui.button(t!("Parquet aktar", "Export Parquet")).clicked() {
                        let _ = self.commands.send(catalog::Command::Export);
                    }
                });
                match &self.exported {
                    Some(Ok(dir)) => {
                        ui.label(t!("Aktarıldı: {}", "Exported: {}", dir.display()));
                    }
                    Some(Err(error)) => {
                        ui.colored_label(
                            egui::Color32::LIGHT_RED,
                            t!("Aktarım hatası: {error}", "Export error: {error}"),
                        );
                    }
                    None => {}
                }
                if wait_ms > 0 && progress.status == "running" {
                    ui.label(t!(
                        "Yeniden deneme: {} sn · Deneme: {}",
                        "Next try: {} s · Tries: {}",
                        wait_ms.saturating_add(999) / 1000,
                        progress.attempts
                    ));
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                }
                if let Some(last) = progress.last_commit {
                    ui.label(t!("Son yerel kayıt: {}", "Last saved: {}", catalog::utc(last)));
                }
                if let Some(error) = &progress.error {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        t!("{} başarısız dilim · {error}", "{} failed slices · {error}", progress.failed),
                    );
                }
                let visible = &self.events[timeline::range(&self.events, self.timeline.window())];
                if visible.is_empty() && progress.status == "complete" {
                    ui.label(t!("Bu aralıkta eşleşen deprem yok.", "No earthquakes in this range."));
                }
                let missing = visible
                    .iter()
                    .filter(|event| event.depth_km.is_none())
                    .count();
                ui.label(t!(
                    "{} / {} deprem · Derinliği eksik: {}",
                    "{} / {} earthquakes · Depth missing: {}",
                    visible.len(),
                    self.events.len(),
                    missing
                ));
            } else if self.error.is_none() {
                ui.spinner();
                ui.label(t!("Yerel katalog açılıyor…", "Opening the local catalog…"));
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, t!("Katalog hatası: {error}", "Catalog error: {error}"));
            }
        });
        egui::TopBottomPanel::bottom("legend").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let depth = |km| {
                    let [r, g, b, _] = scene::depth_color(km);
                    [r, g, b].map(|c| (c * 255.0) as u8)
                };
                let colors = if self.by_cluster {
                    ui.label("ZBZ:");
                    [
                        (CLUSTERED, t!("kümelenmiş", "clustered")),
                        (BACKGROUND, t!("arka plan", "background")),
                        (EXCLUDED, t!("analiz dışı veya hesaplanıyor", "not analysed or calculating")),
                    ]
                } else {
                    ui.label(t!("Derinlik:", "Depth:"));
                    [
                        (depth(0.0), "≤0 km".into()),
                        (depth(50.0), "50 km".into()),
                        (depth(100.0), "≥100 km".into()),
                    ]
                };
                for ([r, g, b], label) in colors {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.5, egui::Color32::from_rgb(r, g, b));
                    ui.label(label);
                }
                ui.separator();
                for m in [3.0, 5.0, 7.0] {
                    let d = scene::diameter(Some(m));
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), d / 2.0, egui::Color32::WHITE);
                    ui.label(format!("M{m:.0}"));
                }
                ui.label(t!("İşaretçi boyu simgeseldir · M bilinmiyorsa küçük nokta", "Marker size is symbolic · Small dot if M is unknown"));
            });
            ui.label(t!("Sol sürükle: döndür · Sağ/orta sürükle veya WASD: kaydır · Tekerlek/+/-: yakınlaştır · R: sıfırla · T/Y: üstten/yandan · Tıkla: seç · Boşluk: oynat · Esc: seçimi temizle", "Left drag: rotate · Right/middle drag or WASD: pan · Wheel/+/-: zoom · R: reset · T/Y: top/side · Click: select · Space: play · Esc: clear selection"));
            ui.label(t!("WGS84 · Derinlik gerçek ölçekte, kaynak düşey referansı doğrulanmamıştır. Kıyılar: Natural Earth.", "WGS84 · Depth at true scale, the source's vertical datum is unverified. Coastlines: Natural Earth."));
        });
        egui::TopBottomPanel::bottom("timeline")
            .show(ctx, |ui| self.timeline.show(ui, &self.large));
        let window = self.timeline.window();
        let range = timeline::range(&self.events, window);
        egui::SidePanel::right("analysis")
            .default_width(270.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.selection_panel(ui);
                    ui.separator();
                    self.analysis_panel(ui, range.clone());
                    ui.separator();
                    ui.small(t!("Gözlem ve geçmiş katalog inceleme aracıdır; deprem tahmini yapmaz.", "A tool for exploring observations and past catalogs; it does not predict earthquakes."));
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            let area = ui.available_rect_before_wrap();
            if area.width() > 1.0 && area.height() > 1.0 {
                let response = ui.allocate_rect(area, egui::Sense::click_and_drag());
                if self.camera.interact(&response, self.home) {
                    self.auto_frame = false;
                }
                if response.clicked() {
                    if let Some(at) = response.interact_pointer_pos() {
                        let hit = scene::pick(&self.events[range.clone()], self.camera, area, at);
                        self.select(hit.map(|i| i + range.start));
                    }
                }
                self.scene.draw(ui, area, self.camera, window);
                if let Some(event) = self
                    .selected
                    .filter(|i| range.contains(i))
                    .map(|i| &self.events[i])
                {
                    if let Some((at, _)) = self.camera.project(event, area) {
                        ui.painter().with_clip_rect(area).circle_stroke(
                            at,
                            scene::diameter(event.magnitude) / 2.0 + 4.0,
                            egui::Stroke::new(2.0_f32, timeline::MARK),
                        );
                    }
                }
            }
        });
    }
}
