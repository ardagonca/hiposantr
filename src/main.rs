#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod ingest;
mod scene;
mod store;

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
        "Deprem Dedektifi",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

struct App {
    commands: mpsc::Sender<catalog::Command>,
    messages: mpsc::Receiver<catalog::Message>,
    progress: Option<store::Progress>,
    error: Option<String>,
    events: Vec<ingest::Event>,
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
            error: None,
            events: Vec::new(),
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
                if let Some(events) = snapshot.events {
                    self.scene.set_events(&events);
                    self.home = scene::Camera::frame(&events);
                    if self.auto_frame {
                        self.camera = self.home;
                    }
                    self.events = events;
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
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll_catalog(ctx);
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.heading("Deprem Dedektifi");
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
                if self.events.is_empty() && progress.status == "complete" {
                    ui.label("Bu aralıkta eşleşen deprem yok.");
                }
                let missing = self
                    .events
                    .iter()
                    .filter(|event| event.depth_km.is_none())
                    .count();
                ui.label(format!(
                    "{} deprem · Derinliği eksik: {}",
                    self.events.len(),
                    missing
                ));
                for event in self
                    .events
                    .iter()
                    .filter(|event| event.magnitude.is_some())
                    .take(2)
                {
                    let depth = event
                        .depth_km
                        .map_or_else(|| "bilinmiyor".into(), |d| format!("{d} km"));
                    ui.label(format!(
                        "{} · {:.4}°K, {:.4}°D · Derinlik: {}",
                        event.id, event.latitude, event.longitude, depth
                    ));
                }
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
            ui.label("Sol sürükle: döndür · Sağ/orta sürükle veya WASD: kaydır · Tekerlek/+/-: yakınlaştır · R: sıfırla · T/Y: üstten/yandan");
            ui.label("WGS84 · Derinlik gerçek ölçekte, kaynak düşey referansı doğrulanmamıştır.");
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            let area = ui.available_rect_before_wrap();
            if area.width() > 1.0 && area.height() > 1.0 {
                let response = ui.allocate_rect(area, egui::Sense::click_and_drag());
                if self.camera.interact(&response, self.home) {
                    self.auto_frame = false;
                }
                self.scene.draw(ui, area, self.camera);
            }
        });
    }
}
