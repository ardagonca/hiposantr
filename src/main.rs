#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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
    timeline: timeline::Timeline,
    selected: Option<usize>,
    history: Option<catalog::History>,
    mag_type: String,
    scene: scene::Scene,
    camera: scene::Camera,
    home: scene::Camera,
    auto_frame: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let state = cc.wgpu_render_state.clone().expect("wgpu renderer");
        let (commands, messages) = catalog::start(&cc.egui_ctx);
        Self {
            commands,
            messages,
            progress: None,
            cut: None,
            cuts: Vec::new(),
            exported: None,
            error: None,
            events: Vec::new(),
            timeline: timeline::Timeline::new(catalog::now_ms()),
            selected: None,
            history: None,
            mag_type: String::new(),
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
                    self.scene.set_events(&events);
                    self.home = scene::Camera::frame(&events);
                    if self.auto_frame {
                        self.camera = self.home;
                    }
                    self.events = events;
                    let types = self.type_counts();
                    if !types.iter().any(|(name, _)| *name == self.mag_type) {
                        let most = types.into_iter().max_by_key(|(_, count)| *count);
                        self.mag_type = most.map(|(name, _)| name).unwrap_or_default();
                    }
                    self.select(id.and_then(|id| self.events.iter().position(|e| e.id == id)));
                }
            }
            Ok(Err(err)) => self.error = Some(err),
            Err(mpsc::TryRecvError::Disconnected) if self.error.is_none() => {
                self.error = Some("Katalog işçisi durdu".into())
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

    fn selection_panel(&self, ui: &mut egui::Ui) {
        ui.heading("Seçili deprem");
        let Some(event) = self.selected.map(|i| &self.events[i]) else {
            ui.label("Sahnede bir depreme tıklayın.");
            return;
        };
        let depth = |event: &ingest::Event| {
            event
                .depth_km
                .map_or_else(|| "bilinmiyor".into(), |d| format!("{d} km"))
        };
        let magnitude = |event: &ingest::Event| {
            event.magnitude.map_or_else(
                || "M bilinmiyor".into(),
                |m| format!("M{m} ({})", event.mag_type.as_deref().unwrap_or("türü yok")),
            )
        };
        ui.strong(magnitude(event));
        ui.label(format!("{} UTC", &catalog::utc(event.origin_time_ms)[..19]));
        ui.label(format!("{:.4}°K, {:.4}°D", event.latitude, event.longitude));
        ui.label(format!("Derinlik: {}", depth(event)));
        ui.small("USGS verisi derinliğin sabit atanıp atanmadığını belirtmez, bu değer sabit atanmış olabilir.");
        ui.hyperlink_to(
            format!("USGS · {}", event.id),
            format!(
                "https://earthquake.usgs.gov/earthquakes/eventpage/{}",
                event.id
            ),
        );
        match &self.history {
            Some((id, rows)) if *id == event.id => {
                ui.label(format!("Kayıt geçmişi: {} sürüm", rows.len()));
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
                ui.label("Kayıt geçmişi yükleniyor…");
            }
        }
    }

    fn completeness_panel(&mut self, ui: &mut egui::Ui, range: std::ops::Range<usize>) {
        ui.heading("Tamlık büyüklüğü (Mc)");
        let types = self.type_counts();
        egui::ComboBox::from_label("Büyüklük türü")
            .selected_text(&self.mag_type)
            .show_ui(ui, |ui| {
                for (name, count) in types {
                    let text = format!("{name} ({count})");
                    ui.selectable_value(&mut self.mag_type, name, text);
                }
            });
        // shortcut: recomputed on every repaint, move to the M5 analysis worker for larger catalogs.
        let total = range.len();
        let result = mine::completeness(
            self.events[range]
                .iter()
                .filter(|e| {
                    let name = e.mag_type.as_deref();
                    name.is_some_and(|name| name.eq_ignore_ascii_case(&self.mag_type))
                })
                .filter_map(|e| e.magnitude),
        );
        ui.label(format!(
            "N: {} · Türü farklı veya bilinmeyen: {}",
            result.n,
            total - result.n
        ));
        let mut line = None;
        match result.mc {
            mine::Mc::Insufficient => ui.strong("yetersiz veri"),
            mine::Mc::Unstable => ui.strong("belirsiz (b kararlı değil)"),
            mine::Mc::Value { mc, method } => {
                line = Some(mc);
                ui.strong(format!("Mc = {mc:.1} · {method}"))
            }
        };
        if let (Some((&low, _)), Some((&high, _))) =
            (result.bins.first_key_value(), result.bins.last_key_value())
        {
            let size = egui::vec2(ui.available_width(), 70.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
            let width = rect.width() / (high - low + 1) as f32;
            let peak = *result.bins.values().max().unwrap_or(&1) as f32;
            let left = |bin: f32| rect.left() + (bin - low as f32) * width;
            for (&bin, &count) in &result.bins {
                let height = (rect.height() * count as f32 / peak).max(1.0);
                let bar = egui::Rect::from_min_max(
                    egui::pos2(left(bin as f32), rect.bottom() - height),
                    egui::pos2(left(bin as f32) + (width - 1.0).max(1.0), rect.bottom()),
                );
                ui.painter()
                    .rect_filled(bar, 0.0, egui::Color32::from_rgb(0x56, 0xB4, 0xE9));
            }
            if let Some(mc) = line {
                let x = left(mc as f32 * 10.0);
                let stroke = egui::Stroke::new(1.5_f32, timeline::MARK);
                ui.painter().vline(x, rect.y_range(), stroke);
            }
            if let Some(at) = response.hover_pos() {
                let bin = low + ((at.x - rect.left()) / width) as i32;
                let count = result.bins.get(&bin).copied().unwrap_or(0);
                response.on_hover_text(format!("M{:.1}: {count} deprem", f64::from(bin) / 10.0));
            }
            ui.small(format!(
                "M{:.1} – M{:.1} · sarı çizgi Mc",
                f64::from(low) / 10.0,
                f64::from(high) / 10.0
            ));
        }
        ui.small("Bütün kutu ve başlangıçtan imlece kadar olan süre için. Uzun aralıklarda yanıltabilir, çünkü eski yıllarda küçük depremlerin çoğu kaydedilmemiştir. Mc için hata payı hesaplanmıyor.");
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
            ui.heading("Hiposantr");
            ui.label("Gözlem ve geçmiş katalog inceleme aracıdır; deprem tahmini yapmaz.");
            ui.separator();
            ui.hyperlink_to(
                "USGS · 1900–tur başlangıcı UTC · 35–43°K, 25–46°D",
                ingest::USGS,
            );
            if let Some(progress) = &self.progress {
                let wait_ms = progress.retry_at.saturating_sub(catalog::now_ms()).max(0);
                ui.horizontal_wrapped(|ui| {
                    let status = match progress.status.as_str() {
                        "complete" => "Yerel katalog hazır / Çevrimdışı",
                        "paused" => "Duraklatıldı / Çevrimdışı",
                        _ if wait_ms > 0 => "Bağlantı bekleniyor / Yerel katalog",
                        _ => "İndiriliyor",
                    };
                    ui.label(status);
                    ui.add(
                        egui::ProgressBar::new(progress.done as f32 / progress.total.max(1) as f32)
                            .text(format!(
                                "{}/{} dilim · {} kayıt",
                                progress.done, progress.total, progress.rows
                            )),
                    );
                    if progress.status == "running" && ui.button("Duraklat").clicked() {
                        let _ = self.commands.send(catalog::Command::Pause);
                    }
                    if progress.status == "paused" && ui.button("Sürdür / Yeniden dene").clicked()
                    {
                        let _ = self.commands.send(catalog::Command::Resume);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(progress.status == "complete", egui::Button::new("Yenile"))
                        .clicked()
                    {
                        let _ = self.commands.send(catalog::Command::Refresh);
                    }
                    let name = |cut: Option<i64>| cut.map_or_else(|| "Son".into(), catalog::utc);
                    let mut selected = self.cut;
                    egui::ComboBox::from_label("Bilgi kesiti")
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
                    if ui.button("Parquet aktar").clicked() {
                        let _ = self.commands.send(catalog::Command::Export);
                    }
                });
                match &self.exported {
                    Some(Ok(dir)) => {
                        ui.label(format!("Aktarıldı: {}", dir.display()));
                    }
                    Some(Err(error)) => {
                        ui.colored_label(
                            egui::Color32::LIGHT_RED,
                            format!("Aktarım hatası: {error}"),
                        );
                    }
                    None => {}
                }
                if wait_ms > 0 && progress.status == "running" {
                    ui.label(format!(
                        "Yeniden deneme: {} sn · Deneme: {}",
                        wait_ms.saturating_add(999) / 1000,
                        progress.attempts
                    ));
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                }
                if let Some(last) = progress.last_commit {
                    ui.label(format!("Son yerel kayıt: {}", catalog::utc(last)));
                }
                if let Some(error) = &progress.error {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        format!("{} başarısız dilim · {error}", progress.failed),
                    );
                }
                let visible = &self.events[timeline::range(&self.events, self.timeline.window())];
                if visible.is_empty() && progress.status == "complete" {
                    ui.label("Bu aralıkta eşleşen deprem yok.");
                }
                let missing = visible
                    .iter()
                    .filter(|event| event.depth_km.is_none())
                    .count();
                ui.label(format!(
                    "{} / {} deprem · Derinliği eksik: {}",
                    visible.len(),
                    self.events.len(),
                    missing
                ));
            } else if self.error.is_none() {
                ui.spinner();
                ui.label("Yerel katalog açılıyor…");
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("Katalog hatası: {error}"));
            }
        });
        egui::TopBottomPanel::bottom("legend").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Derinlik:");
                for (depth, label) in [(0.0, "≤0 km"), (50.0, "50 km"), (100.0, "≥100 km")] {
                    let [r, g, b, _] = scene::depth_color(depth);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.5, egui::Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
                    ui.label(label);
                }
                ui.separator();
                for m in [3.0, 5.0, 7.0] {
                    let d = scene::diameter(Some(m));
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), d / 2.0, egui::Color32::WHITE);
                    ui.label(format!("M{m:.0}"));
                }
                ui.label("İşaretçi boyu simgeseldir · M bilinmiyorsa küçük nokta");
            });
            ui.label("Sol sürükle: döndür · Sağ/orta sürükle veya WASD: kaydır · Tekerlek/+/-: yakınlaştır · R: sıfırla · T/Y: üstten/yandan · Tıkla: seç · Boşluk: oynat · Esc: seçimi temizle");
            ui.label("WGS84 · Derinlik gerçek ölçekte, kaynak düşey referansı doğrulanmamıştır. Kıyılar: Natural Earth.");
        });
        egui::TopBottomPanel::bottom("timeline")
            .show(ctx, |ui| self.timeline.show(ui, &self.events));
        let window = self.timeline.window();
        let range = timeline::range(&self.events, window);
        egui::SidePanel::right("analysis")
            .default_width(270.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.selection_panel(ui);
                    ui.separator();
                    self.completeness_panel(ui, range.clone());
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
