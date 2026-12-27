//! Drives the whole app without a window, on a real GPU: UI checks and the timings in
//! docs/dogrulama.md.
use crate::{catalog, ingest, store, App};
use eframe::{egui, egui_wgpu, wgpu};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson");
const YEAR_2000: i64 = 946_684_800_000;

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

struct Screen {
    app: App,
    ctx: egui::Context,
    state: egui_wgpu::RenderState,
    target: wgpu::TextureView,
    size: [u32; 2],
    start: Instant,
    messages: mpsc::SyncSender<catalog::Message>,
    commands: mpsc::Receiver<catalog::Command>,
}

impl Screen {
    fn new(power_preference: wgpu::PowerPreference) -> Self {
        let size = [1920, 1080];
        let config = egui_wgpu::WgpuConfiguration {
            wgpu_setup: egui_wgpu::WgpuSetupCreateNew {
                power_preference,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let state = block_on(async {
            let instance = config.wgpu_setup.new_instance().await;
            egui_wgpu::RenderState::create(&config, &instance, None, None, 1, false).await
        })
        .unwrap();
        let target = state
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: state.target_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let ctx = egui::Context::default();
        let (sender, commands) = mpsc::channel();
        let (messages, receiver) = mpsc::sync_channel(2);
        Self {
            app: App::with(&ctx, state.clone(), (sender, receiver)),
            ctx,
            state,
            target,
            size,
            start: Instant::now(),
            messages,
            commands,
        }
    }

    fn load(&self, events: Vec<ingest::Event>) {
        let snapshot = catalog::Snapshot {
            progress: store::Progress {
                total: 1,
                done: 1,
                failed: 0,
                rows: events.len() as i64,
                last_commit: None,
                status: "complete".into(),
                error: None,
                retry_at: 0,
                attempts: 0,
            },
            events: Some(events),
            cut: None,
            cuts: Vec::new(),
            exported: None,
            history: None,
        };
        assert!(self.messages.try_send(Ok(snapshot)).is_ok());
    }

    /// One frame, waiting for the GPU to finish it. Returns the drawn texts.
    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
        let points = egui::vec2(self.size[0] as f32, self.size[1] as f32);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)),
            time: Some(self.start.elapsed().as_secs_f64()),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run(input, |ctx| {
            eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest());
        });
        let mut texts = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut texts);
        }
        let jobs = self.ctx.tessellate(output.shapes, 1.0);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: self.size,
            pixels_per_point: 1.0,
        };
        let (device, queue) = (&self.state.device, &self.state.queue);
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut renderer = self.state.renderer.write();
        for (id, delta) in &output.textures_delta.set {
            renderer.update_texture(device, queue, *id, delta);
        }
        let mut buffers = renderer.update_buffers(device, queue, &mut encoder, &jobs, &screen);
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target,
                    resolve_target: None,
                    ops: wgpu::Operations::default(),
                })],
                ..Default::default()
            })
            .forget_lifetime();
        renderer.render(&mut pass, &jobs, &screen);
        drop(pass);
        buffers.push(encoder.finish());
        queue.submit(buffers);
        for id in &output.textures_delta.free {
            renderer.free_texture(id);
        }
        device.poll(wgpu::Maintain::Wait);
        texts
    }

    fn click(&mut self, at: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![press(at, true)]);
        self.frame(vec![press(at, false)]);
    }

    fn key(&mut self, key: egui::Key) {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }

    /// Draws until a text starting with `text` shows, and returns it with its place.
    fn wait_for(&mut self, text: &str) -> (String, egui::Rect) {
        let start = Instant::now();
        loop {
            let texts = self.frame(Vec::new());
            if let Some(found) = texts.into_iter().find(|(t, _)| t.starts_with(text)) {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "{text}");
        }
    }
}

fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn collect(shape: &egui::Shape, texts: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => {
            texts.push((text.galley.text().into(), text.visual_bounding_rect()));
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, texts)),
        _ => {}
    }
}

#[test]
fn keys_lock_and_cluster_colours_work_in_the_whole_app() {
    let mut screen = Screen::new(wgpu::PowerPreference::HighPerformance);
    let mut events = ingest::parse_batch(FIXTURE).unwrap().events;
    events.sort_by_key(|event| event.origin_time_ms);
    screen.load(events);
    screen.wait_for("b = 1.40");
    assert_eq!(screen.app.mag_type, "mb");

    // The lock keeps Mc and b while the cursor moves, until the box is cleared.
    let (_, lock) = screen.wait_for("Mc ve b'yi kilitle");
    screen.click(lock.center());
    assert_eq!(screen.app.lock.as_ref().map(|lock| lock.mc), Some(43));
    screen.wait_for("Kilitli: Mc 4.3, b 1.40");

    // Space toggles playback, which starts over because the cursor is at the end.
    let end = screen.app.timeline.window().1;
    screen.key(egui::Key::Space);
    assert!(screen.app.timeline.window().1 < end);
    screen.key(egui::Key::Space);
    let stopped = screen.app.timeline.window().1;
    screen.frame(Vec::new());
    assert_eq!(screen.app.timeline.window().1, stopped);

    let (text, _) = screen.wait_for("Kilitli: Mc 4.3, b 1.40");
    assert!(text.contains("sonraki depremler de var"));
    let (_, lock) = screen.wait_for("Mc ve b'yi kilitle");
    screen.click(lock.center());
    assert!(screen.app.lock.is_none());

    // Escape clears the selection.
    screen.app.select(Some(3));
    assert!(matches!(
        screen.commands.try_recv(),
        Ok(catalog::Command::History(_))
    ));
    // In English no Turkish text is left, apart from the button that switches back.
    // The choice is saved; keep it out of the real profile.
    let profile = std::env::temp_dir().join(format!("hiposantr-lang-{}", std::process::id()));
    std::env::set_var("LOCALAPPDATA", &profile);
    let (_, button) = screen.wait_for("English");
    screen.click(button.center());
    assert!(crate::lang::english());
    crate::lang::set(false);
    crate::lang::load();
    assert!(crate::lang::english());
    std::fs::remove_dir_all(&profile).unwrap();
    let mut english = screen.frame(Vec::new());
    screen.key(egui::Key::Escape);
    assert_eq!(screen.app.selected, None);
    screen.app.by_cluster = true;
    english.extend(screen.frame(Vec::new()));
    crate::lang::set(false);
    assert!(english
        .iter()
        .any(|(text, _)| text == "Selected earthquake"));
    for (text, _) in english.iter().filter(|(text, _)| text != "Türkçe") {
        assert!(!text.contains(|c| "çğıöşüÇĞİÖŞÜ".contains(c)), "{text}");
    }
    screen.wait_for("Seçili deprem");
}

/// Realistic records: fixture features with new ids, times, places and magnitudes (b = 1).
fn batch(range: std::ops::Range<i64>) -> String {
    let mut collection: serde_json::Value = serde_json::from_slice(FIXTURE).unwrap();
    let pool = collection["features"].take();
    let features: Vec<_> = range
        .clone()
        .map(|i| {
            let mut feature = pool[i as usize % pool.as_array().unwrap().len()].clone();
            feature["id"] = format!("sentetik{i}").into();
            let properties = &mut feature["properties"];
            properties["type"] = "earthquake".into();
            properties["time"] = (YEAR_2000 + i * 800_000).into();
            properties["magType"] = "mb".into();
            let part = (i * 7919 % 99_991 + 1) as f64 / 99_991.0;
            properties["mag"] = (((2.0 - part.log10()) * 10.0).round() / 10.0).into();
            feature["geometry"]["coordinates"] = serde_json::json!([
                25.0 + (i * 104_729 % 21_000) as f64 / 1000.0,
                35.0 + (i * 15_485_863 % 8000) as f64 / 1000.0,
                (i * 31 % 400) as f64 / 10.0,
            ]);
            feature
        })
        .collect();
    collection["metadata"]["count"] = features.len().into();
    collection["features"] = features.into();
    collection.to_string()
}

/// Run with: cargo test --release frame_time -- --ignored --nocapture --test-threads=1
#[test]
#[ignore = "timing, meaningful only in release"]
fn frame_time() {
    let mut events = Vec::new();
    for start in (0..250_000).step_by(10_000) {
        events.extend(
            ingest::parse_batch(batch(start..start + 10_000).as_bytes())
                .unwrap()
                .events,
        );
    }
    for power in [
        wgpu::PowerPreference::LowPower,
        wgpu::PowerPreference::HighPerformance,
    ] {
        let mut screen = Screen::new(power);
        let info = screen.state.adapter.get_info();
        screen.load(events.clone());
        let scene = egui::pos2(300.0, 500.0);
        screen.frame(vec![egui::Event::PointerMoved(scene)]);
        screen.frame(vec![press(scene, true)]);
        let begin = Instant::now();
        let (mut spent, mut reload, mut x) = (Vec::new(), 1, 0.0_f32);
        let warm = Duration::from_secs(10);
        while begin.elapsed() < warm + Duration::from_secs(60) {
            // The catalog changes every 15 s, which uploads the scene and restarts the analysis.
            if begin.elapsed() > Duration::from_secs(15 * reload) {
                screen.load(events.clone());
                reload += 1;
            }
            x += 4.0;
            let at = scene + egui::vec2((x % 2000.0 - 1000.0).abs(), 0.0);
            let start = Instant::now();
            screen.frame(vec![egui::Event::PointerMoved(at)]);
            if begin.elapsed() > warm {
                spent.push(start.elapsed());
            }
        }
        spent.sort();
        println!(
            "{} ({:?}): {} kare, ortanca {:?}, p95 {:?}, p99 {:?}, en uzun {:?}",
            info.name,
            info.backend,
            spent.len(),
            spent[spent.len() / 2],
            spent[spent.len() * 95 / 100],
            spent[spent.len() * 99 / 100],
            spent[spent.len() - 1]
        );
        assert_eq!(screen.app.events.len(), 250_000);
    }
}

/// Writes a synthetic catalog the way the app does and leaves it in HIPOSANTR_OLCUM.
/// Run with: cargo test --release ingest_rate -- --ignored --nocapture
#[test]
#[ignore = "timing, meaningful only in release"]
fn ingest_rate() {
    let dir = std::path::PathBuf::from(std::env::var("HIPOSANTR_OLCUM").unwrap());
    let total: i64 = std::env::var("HIPOSANTR_OLAY").map_or(250_000, |n| n.parse().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    // A run ending in the future never asks the network for updates.
    let end = catalog::now_ms() + 365 * 86_400_000;
    let step = 10_000;
    let windows: Vec<_> = (0..total / step)
        .map(|i| store::Window { start: i, end: i })
        .collect();
    let mut store = store::Store::open(&dir.join("catalog.duckdb")).unwrap();
    store.initialize(end, &windows).unwrap();
    let mut write = Duration::ZERO;
    for window in windows {
        let text = batch(window.start * step..(window.start + 1) * step);
        let start = Instant::now();
        let events = ingest::parse_batch(text.as_bytes()).unwrap().events;
        store.activate(window).unwrap();
        store.commit(window, &events, catalog::now_ms()).unwrap();
        write += start.elapsed();
    }
    let start = Instant::now();
    assert_eq!(store.events(None).unwrap().len() as i64, total);
    println!(
        "{total} olay: ayrıştırma ve yazma {write:?}, {:.0} olay/sn; tamamını okuma {:?}",
        total as f64 / write.as_secs_f64(),
        start.elapsed()
    );
}
