// WGS84 coordinates in kilometres. Rotate centred ECEF offsets into the
// regional east/north/up frame without changing the scale of any axis.
use crate::ingest::Event;
use eframe::{egui, egui_wgpu, wgpu};
use wgpu::util::DeviceExt;

const LAT: f64 = 39.0;
const LON: f64 = 35.5;
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
type Vertex = [f32; 8];

fn ecef(longitude: f64, latitude: f64, depth: f64) -> [f64; 3] {
    let (sin_lat, cos_lat) = latitude.to_radians().sin_cos();
    let (sin_lon, cos_lon) = longitude.to_radians().sin_cos();
    let a = 6378.137;
    let e2 = 6.694_379_990_141_316e-3;
    let n = a / (1.0 - e2 * sin_lat * sin_lat).sqrt();
    [
        (n - depth) * cos_lat * cos_lon,
        (n - depth) * cos_lat * sin_lon,
        (n * (1.0 - e2) - depth) * sin_lat,
    ]
}

pub fn local(longitude: f64, latitude: f64, depth: f64) -> [f64; 3] {
    let [x, y, z] = ecef(longitude, latitude, depth);
    let [cx, cy, cz] = ecef(LON, LAT, 0.0);
    let (x, y, z) = (x - cx, y - cy, z - cz);
    let (slon, clon) = LON.to_radians().sin_cos();
    let (slat, clat) = LAT.to_radians().sin_cos();
    [
        -slon * x + clon * y,
        -slat * clon * x - slat * slon * y + clat * z,
        clat * clon * x + clat * slon * y + slat * z,
    ]
}

fn vertex(lon: f64, lat: f64, depth: f64, diameter: f32, color: [f32; 4]) -> Vertex {
    let [x, y, z] = local(lon, lat, depth).map(|value| value as f32);
    [x, y, z, diameter, color[0], color[1], color[2], color[3]]
}

pub fn diameter(magnitude: Option<f64>) -> f32 {
    magnitude.map_or(3.0, |m| {
        (3.0 * 1.45_f64.powf(m - 3.0)).clamp(3.0, 16.0) as f32
    })
}

pub fn depth_color(depth: f64) -> [f32; 4] {
    // Cividis: yellow (shallow), neutral (middle), blue (deep).
    let t = (depth / 100.0).clamp(0.0, 1.0) as f32;
    let (a, b, t) = if t < 0.5 {
        ([0.99, 0.91, 0.15], [0.49, 0.48, 0.47], t * 2.0)
    } else {
        ([0.49, 0.48, 0.47], [0.0, 0.13, 0.31], (t - 0.5) * 2.0)
    };
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        1.0,
    ]
}

fn grid() -> Vec<Vertex> {
    let mut lines = Vec::new();
    let color = [0.15, 0.20, 0.26, 0.45];
    for lat in 35..=43 {
        for lon in 25..46 {
            for endpoint in [lon, lon + 1] {
                lines.push(vertex(f64::from(endpoint), f64::from(lat), 0.0, 0.0, color));
            }
        }
    }
    for lon in 25..=46 {
        for lat in 35..43 {
            for endpoint in [lat, lat + 1] {
                lines.push(vertex(f64::from(lon), f64::from(endpoint), 0.0, 0.0, color));
            }
        }
    }
    lines
}

/// Natural Earth 1:50m coastline, clipped to the catalog box (assets/README.md).
fn coast() -> Vec<Vertex> {
    let lines: Vec<Vec<[f64; 2]>> =
        serde_json::from_str(include_str!("../assets/coast.json")).expect("embedded coastline");
    let color = [0.42, 0.49, 0.58, 1.0];
    lines
        .iter()
        .flat_map(|line| line.windows(2).flatten())
        .map(|[lon, lat]| vertex(*lon, *lat, 0.0, 0.0, color))
        .collect()
}

/// Front-most event drawn under the pointer, or else the nearest one within a few points.
pub fn pick(events: &[Event], camera: Camera, area: egui::Rect, at: egui::Pos2) -> Option<usize> {
    let mut best: Option<((bool, f32), usize)> = None;
    for (i, event) in events.iter().enumerate() {
        let Some((position, depth)) = camera.project(event, area) else {
            continue;
        };
        let distance = position.distance(at);
        let missed = distance > diameter(event.magnitude) / 2.0;
        if missed && distance > 6.0 {
            continue;
        }
        let rank = (missed, if missed { distance } else { depth });
        // Later instances are drawn over earlier ones at equal depth.
        if best.is_none_or(|(other, _)| rank <= other) {
            best = Some((rank, i));
        }
    }
    best.map(|(_, i)| i)
}

struct Geometry {
    buffer: wgpu::Buffer,
    count: u32,
}

struct PendingGeometry {
    geometry: Geometry,
    times: Vec<i64>,
    vertices: Vec<Vertex>,
    written: usize,
}

impl Geometry {
    fn new(device: &wgpu::Device, vertices: &[Vertex]) -> Self {
        let buffer = if vertices.is_empty() {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 32,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            })
        } else {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            })
        };
        Self {
            buffer,
            count: vertices.len() as u32,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Camera {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: egui::Vec2,
    focus: [f32; 3],
    radius: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 0.15,
            pitch: 0.25,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            focus: [0.0; 3],
            radius: 1000.0,
        }
    }
}

impl Camera {
    pub fn frame(events: &[Event]) -> Self {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for event in events {
            if let Some(depth) = event.depth_km {
                for (i, value) in local(event.longitude, event.latitude, depth)
                    .into_iter()
                    .enumerate()
                {
                    low[i] = low[i].min(value);
                    high[i] = high[i].max(value);
                }
            }
        }
        if !low[0].is_finite() {
            return Self::default();
        }
        let focus = std::array::from_fn(|i| ((low[i] + high[i]) / 2.0) as f32);
        let radius = ((0..3)
            .map(|i| (high[i] - low[i]).powi(2))
            .sum::<f64>()
            .sqrt()
            / 2.0)
            .max(15.0) as f32;
        Self {
            focus,
            radius,
            ..Self::default()
        }
    }

    pub fn interact(&mut self, response: &egui::Response, home: Self) -> bool {
        let before = *self;
        let size = response.rect.size();
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Primary) {
            self.yaw += delta.x * 0.008;
            self.pitch = (self.pitch + delta.y * 0.008).clamp(-1.55, 1.57);
        }
        let scale = self.scale(size);
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            self.pan += egui::vec2(delta.x, -delta.y) / scale;
        }
        if response.hovered() || response.has_focus() {
            response.ctx.input(|input| {
                let key = |key| i32::from(input.key_down(key)) as f32;
                let pressed = |key| input.key_pressed(key);
                self.pan += egui::vec2(
                    key(egui::Key::D) + key(egui::Key::ArrowRight)
                        - key(egui::Key::A)
                        - key(egui::Key::ArrowLeft),
                    key(egui::Key::W) + key(egui::Key::ArrowUp)
                        - key(egui::Key::S)
                        - key(egui::Key::ArrowDown),
                ) * (10.0 / scale);
                let wheel = if response.hovered() {
                    input.smooth_scroll_delta.y
                } else {
                    0.0
                };
                let zoom = wheel * 0.002
                    + 0.12
                        * ((i32::from(pressed(egui::Key::Plus))
                            - i32::from(pressed(egui::Key::Minus)))
                            as f32);
                self.zoom = (self.zoom * zoom.exp()).clamp(0.1, 1000.0);
                if pressed(egui::Key::R) {
                    *self = home;
                }
                if pressed(egui::Key::T) {
                    self.pitch = std::f32::consts::FRAC_PI_2;
                }
                if pressed(egui::Key::Y) {
                    self.pitch = 0.0;
                }
            });
        }
        *self != before
    }

    /// Screen position and depth of an event, matching the shader; None without a depth.
    pub fn project(self, event: &Event, area: egui::Rect) -> Option<(egui::Pos2, f32)> {
        let point = local(event.longitude, event.latitude, event.depth_km?).map(|v| v as f32);
        let rows = self.uniform(area.size());
        let [x, y, z] =
            [0, 1, 2].map(|r| (0..3).map(|i| rows[r][i] * point[i]).sum::<f32>() + rows[r][3]);
        let offset = egui::vec2(x * area.width(), -y * area.height()) / 2.0;
        Some((area.center() + offset, z))
    }

    fn scale(self, size: egui::Vec2) -> f32 {
        size.x.min(size.y) / (2.3 * self.radius) * self.zoom
    }

    fn uniform(self, size: egui::Vec2) -> [[f32; 4]; 4] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let scale = self.scale(size);
        let sx = 2.0 * scale / size.x;
        let sy_scale = 2.0 * scale / size.y;
        let mut rows = [
            [cy * sx, sy * sx, 0.0, self.pan.x * sx],
            [
                -sy * sp * sy_scale,
                cy * sp * sy_scale,
                cp * sy_scale,
                self.pan.y * sy_scale,
            ],
            [-sy * cp / 4000.0, cy * cp / 4000.0, -sp / 4000.0, 0.5],
            [1.0 / size.x, 1.0 / size.y, 0.0, 0.0],
        ];
        for row in &mut rows[..3] {
            row[3] -= (0..3).map(|i| row[i] * self.focus[i]).sum::<f32>();
        }
        rows
    }
}

struct Targets {
    size: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    id: egui::TextureId,
}

pub struct Scene {
    state: egui_wgpu::RenderState,
    grid: Geometry,
    events: Geometry,
    times: Vec<i64>,
    pending: Option<PendingGeometry>,
    lines: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    targets: Option<Targets>,
}

impl Scene {
    pub fn new(state: egui_wgpu::RenderState) -> Self {
        let device = &state.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Earthquake scene"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scene.wgsl").into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = |points: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if points {
                        "point_vertex"
                    } else {
                        "line_vertex"
                    }),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: if points {
                            wgpu::VertexStepMode::Instance
                        } else {
                            wgpu::VertexStepMode::Vertex
                        },
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                    }],
                },
                primitive: wgpu::PrimitiveState {
                    topology: if points {
                        wgpu::PrimitiveTopology::TriangleList
                    } else {
                        wgpu::PrimitiveTopology::LineList
                    },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: points,
                    depth_compare: if points {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    },
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if points {
                        "point_fragment"
                    } else {
                        "line_fragment"
                    }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        let lines = pipeline(false);
        let points = pipeline(true);
        Self {
            grid: Geometry::new(device, &[grid(), coast()].concat()),
            events: Geometry::new(device, &[]),
            times: Vec::new(),
            pending: None,
            state,
            lines,
            points,
            uniform,
            bind,
            targets: None,
        }
    }

    /// Events must be sorted by origin time; the window then selects one instance range.
    pub fn set_events(&mut self, events: &[Event], color: impl Fn(usize) -> [f32; 4]) {
        let vertices: Vec<_> = events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| {
                let depth = event.depth_km?;
                Some(vertex(
                    event.longitude,
                    event.latitude,
                    depth,
                    diameter(event.magnitude),
                    color(i),
                ))
            })
            .collect();
        let buffer = self.state.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Earthquake instances"),
            size: (vertices.len().max(1) * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.pending = Some(PendingGeometry {
            geometry: Geometry {
                buffer,
                count: vertices.len() as u32,
            },
            times: events
                .iter()
                .filter(|event| event.depth_km.is_some())
                .map(|event| event.origin_time_ms)
                .collect(),
            vertices,
            written: 0,
        });
    }

    fn upload(&mut self, ctx: &egui::Context) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        const FRAME_VERTICES: usize = (4 * 1024 * 1024 - 64) / std::mem::size_of::<Vertex>();
        let end = (pending.written + FRAME_VERTICES).min(pending.vertices.len());
        if end > pending.written {
            self.state.queue.write_buffer(
                &pending.geometry.buffer,
                (pending.written * std::mem::size_of::<Vertex>()) as u64,
                bytemuck::cast_slice(&pending.vertices[pending.written..end]),
            );
        }
        pending.written = end;
        if end == pending.vertices.len() {
            let pending = self.pending.take().unwrap();
            self.events = pending.geometry;
            self.times = pending.times;
        } else {
            ctx.request_repaint();
        }
    }

    pub fn draw(
        &mut self,
        ui: &egui::Ui,
        area: egui::Rect,
        camera: Camera,
        (start, end): (i64, i64),
    ) {
        self.upload(ui.ctx());
        let first = self.times.partition_point(|time| *time < start) as u32;
        let last = self.times.partition_point(|time| *time <= end) as u32;
        let size = area.size();
        let pixels = size * ui.ctx().pixels_per_point();
        let dimensions = [
            pixels.x.round().max(1.0) as u32,
            pixels.y.round().max(1.0) as u32,
        ];
        if self
            .targets
            .as_ref()
            .is_none_or(|target| target.size != dimensions)
        {
            let device = &self.state.device;
            let texture = |format, usage| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: wgpu::Extent3d {
                            width: dimensions[0],
                            height: dimensions[1],
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let color = texture(
                COLOR_FORMAT,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            );
            let depth = texture(DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let mut renderer = self.state.renderer.write();
            let id = if let Some(target) = &self.targets {
                renderer.update_egui_texture_from_wgpu_texture(
                    device,
                    &color,
                    wgpu::FilterMode::Nearest,
                    target.id,
                );
                target.id
            } else {
                renderer.register_native_texture(device, &color, wgpu::FilterMode::Nearest)
            };
            self.targets = Some(Targets {
                size: dimensions,
                color,
                depth,
                id,
            });
        }
        let target = self.targets.as_ref().unwrap();
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            area,
            Draw {
                color: target.color.clone(),
                depth: target.depth.clone(),
                grid: self.grid.buffer.clone(),
                grid_count: self.grid.count,
                events: self.events.buffer.clone(),
                event_range: first..last.max(first),
                lines: self.lines.clone(),
                points: self.points.clone(),
                uniform: self.uniform.clone(),
                bind: self.bind.clone(),
                view: camera.uniform(size),
            },
        ));
        ui.painter().image(
            target.id,
            area,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}

struct Draw {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    grid: wgpu::Buffer,
    grid_count: u32,
    events: wgpu::Buffer,
    event_range: std::ops::Range<u32>,
    lines: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    view: [[f32; 4]; 4],
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(
        &self,
        _: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        _: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.view));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0033,
                        g: 0.0048,
                        b: 0.007,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth,
                stencil_ops: None,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_pipeline(&self.lines);
        pass.set_vertex_buffer(0, self.grid.slice(..));
        pass.draw(0..self.grid_count, 0..1);
        pass.set_pipeline(&self.points);
        pass.set_vertex_buffer(0, self.events.slice(..));
        pass.draw(0..6, self.event_range.clone());
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        _: &mut wgpu::RenderPass<'static>,
        _: &egui_wgpu::CallbackResources,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_metric_and_negative_depth_is_above_surface() {
        let surface = local(37.0143, 37.2256, 0.0);
        let deep = local(37.0143, 37.2256, 100.0);
        let distance = (0..3)
            .map(|i| (surface[i] - deep[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((distance - 100.0).abs() < 1e-9);
        assert!(local(LON, LAT, -3.4)[2] > 3.399);
        let metre = local(37.0143, 37.2256, 0.001);
        let distance = (0..3)
            .map(|i| (surface[i] - metre[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((distance - 0.001).abs() < 1e-9);
    }

    #[test]
    fn orbit_changes_projection_at_true_scale() {
        let size = egui::vec2(800.0, 500.0);
        let top = Camera {
            pitch: std::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        let side = Camera { pitch: 0.0, ..top };
        assert!(top.uniform(size)[1][2].abs() < 1e-7);
        assert!((side.uniform(size)[1][2] * size.y / 2.0 - side.scale(size)).abs() < 1e-7);
        assert_ne!(top.uniform(size), side.uniform(size));
    }

    #[test]
    fn camera_frames_actual_fixture_at_true_scale() {
        let batch = crate::ingest::parse_batch(
            &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..],
        )
        .unwrap();
        let events: Vec<_> = batch
            .events
            .into_iter()
            .filter(|e| (1675641600000..1675728000000).contains(&e.origin_time_ms))
            .collect();
        assert!(!events.is_empty());
        let camera = Camera::frame(&events);
        let size = egui::vec2(800.0, 500.0);
        let uniform = camera.uniform(size);
        for event in events {
            let Some(depth) = event.depth_km else {
                continue;
            };
            let point = local(event.longitude, event.latitude, depth).map(|v| v as f32);
            for row in &uniform[..2] {
                let projected = (0..3).map(|i| row[i] * point[i]).sum::<f32>() + row[3];
                assert!(projected.abs() < 0.9);
            }
        }
        assert!(camera.pitch < 0.4);
        assert!(camera.radius < 1000.0);
    }

    #[test]
    fn click_selects_the_front_event_and_skips_missing_depths() {
        let mut events = crate::ingest::parse_batch(
            &include_bytes!("../tests/fixtures/turkey_2023_02_06_08.geojson")[..],
        )
        .unwrap()
        .events;
        events.truncate(3);
        // Synthetic: same epicentre, seen from above; the shallow event covers the deep one.
        for (event, depth) in events.iter_mut().zip([Some(5.0), Some(50.0), None]) {
            (event.longitude, event.latitude) = (37.0, 38.0);
            event.depth_km = depth;
        }
        let area = egui::Rect::from_min_size(egui::pos2(30.0, 40.0), egui::vec2(800.0, 500.0));
        let camera = Camera {
            pitch: std::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        let (at, _) = camera.project(&events[0], area).unwrap();
        assert!(area.contains(at));
        assert_eq!(pick(&events, camera, area, at), Some(0));
        assert_eq!(pick(&events[1..], camera, area, at), Some(0));
        assert_eq!(pick(&events[2..], camera, area, at), None);
        assert_eq!(
            pick(&events, camera, area, at + egui::vec2(60.0, 0.0)),
            None
        );
        // East is to the right and north is up on screen.
        events[1].longitude = 38.0;
        events[1].latitude = 39.0;
        let (other, _) = camera.project(&events[1], area).unwrap();
        assert!(other.y < at.y);
    }

    #[test]
    fn coastline_stays_inside_the_catalog_box() {
        let lines: Vec<Vec<[f64; 2]>> =
            serde_json::from_str(include_str!("../assets/coast.json")).unwrap();
        assert!(lines
            .iter()
            .flatten()
            .all(|[lon, lat]| { (25.0..=46.0).contains(lon) && (35.0..=43.0).contains(lat) }));
        assert!(!coast().is_empty() && coast().len().is_multiple_of(2));
    }
}
