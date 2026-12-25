struct Camera {
    right: vec4<f32>,
    up: vec4<f32>,
    depth: vec4<f32>,
    pixel: vec4<f32>,
};
@group(0) @binding(0) var<uniform> camera: Camera;

struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) corner: vec2<f32>,
};

fn project(position: vec3<f32>) -> vec4<f32> {
    let p = vec4<f32>(position, 1.0);
    return vec4<f32>(dot(camera.right, p), dot(camera.up, p), dot(camera.depth, p), 1.0);
}

@vertex fn line_vertex(@location(0) data: vec4<f32>, @location(1) color: vec4<f32>) -> Output {
    return Output(project(data.xyz), color, vec2<f32>(0.0));
}

@vertex fn point_vertex(@location(0) data: vec4<f32>, @location(1) color: vec4<f32>, @builtin(vertex_index) index: u32) -> Output {
    let corners = array<vec2<f32>, 6>(vec2(-1.0,-1.0), vec2(1.0,-1.0), vec2(-1.0,1.0), vec2(-1.0,1.0), vec2(1.0,-1.0), vec2(1.0,1.0));
    let corner = corners[index];
    let center = project(data.xyz);
    let offset = corner * data.w * camera.pixel.xy;
    return Output(center + vec4<f32>(offset, 0.0, 0.0), color, corner);
}

fn linear_color(color: vec4<f32>) -> vec4<f32> {
    let rgb = select(color.rgb / 12.92, pow((color.rgb + 0.055) / 1.055, vec3<f32>(2.4)), color.rgb > vec3<f32>(0.04045));
    return vec4<f32>(rgb, color.a);
}

@fragment fn line_fragment(input: Output) -> @location(0) vec4<f32> {
    return linear_color(input.color);
}

@fragment fn point_fragment(input: Output) -> @location(0) vec4<f32> {
    if dot(input.corner, input.corner) > 1.0 { discard; }
    return linear_color(input.color);
}
