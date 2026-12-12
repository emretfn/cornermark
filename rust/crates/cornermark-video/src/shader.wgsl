// The video compositor's one shader (Swift `ExportFrameRenderer.draw`). Up to three draws per
// frame: mode 0 copies the backdrop (fill and shadow, drawn once on the CPU) pixel for pixel;
// mode 1 draws the recording where the crop puts it, clipped to the rounded frame; mode 2 lays
// the overlays (camera, rings, badge, pointer; premultiplied, painted on the CPU) over it pixel
// for pixel, inside the same clip. Everything is in
// target pixels, y down, on 8-bit sRGB-encoded values as CoreGraphics composites them.

struct Draw {
    size: vec2<f32>,
    mode: u32,
    clip_on: u32,
    // The rectangle the draw covers.
    quad: vec4<f32>,
    // The recording's rounded frame (x, y, w, h) and its corner radius.
    frame: vec4<f32>,
    radius: f32,
    _pad0: f32,
    // The texture's size in texels.
    texels: vec2<f32>,
    // Where the whole picture lands (x, y, w, h).
    picture: vec4<f32>,
}

@group(0) @binding(0) var<uniform> d: Draw;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let corner = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));
    let p = d.quad.xy + corner * d.quad.zw;
    let ndc = vec2<f32>(p.x / d.size.x * 2.0 - 1.0, 1.0 - p.y / d.size.y * 2.0);
    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    return out;
}

fn catmull_rom(t: f32) -> f32 {
    let x = abs(t);
    if x < 1.0 {
        return (1.5 * x - 2.5) * x * x + 1.0;
    }
    if x < 2.0 {
        return ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0;
    }
    return 0.0;
}

// Area coverage of a pixel by the rounded rectangle, from its signed distance.
fn coverage(p: vec2<f32>) -> f32 {
    let half = d.frame.zw * 0.5;
    let c = d.frame.xy + half;
    let r = min(d.radius, min(half.x, half.y));
    let q = abs(p - c) - half + vec2<f32>(r, r);
    let dist = length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
    return clamp(0.5 - dist, 0.0, 1.0);
}

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.pos.xy;
    if d.mode == 0u {
        return vec4<f32>(textureSampleLevel(tex, smp, p / d.size, 0.0).rgb, 1.0);
    }
    var cov = 1.0;
    if d.clip_on == 1u {
        cov = coverage(p);
    }
    if cov <= 0.0 {
        discard;
    }
    if d.mode == 2u {
        return textureLoad(tex, vec2<i32>(floor(p)), 0) * cov;
    }
    // One to one on whole pixels (an export at the original size): the texel itself, which is
    // what the filter below gives there too.
    let offset = d.picture.xy - floor(d.picture.xy);
    if all(abs(d.picture.zw - d.texels) < vec2<f32>(0.001, 0.001)) && all(offset == vec2<f32>(0.0, 0.0)) {
        let texel = vec2<i32>(floor(p - d.picture.xy));
        let rgb1 = textureLoad(tex, clamp(texel, vec2<i32>(0, 0), vec2<i32>(d.texels) - vec2<i32>(1, 1)), 0).rgb;
        return vec4<f32>(rgb1 * cov, cov);
    }
    // Catmull-Rom, widened by the shrink factor so it averages what it shrinks (CoreGraphics'
    // high-quality interpolation is closest to it, see learnings/V1.md); interpolating when the
    // picture is enlarged. Up to 6× shrink each way; beyond it, it starts to skip texels.
    let ratio = clamp(d.texels / d.picture.zw, vec2<f32>(1.0, 1.0), vec2<f32>(6.0, 6.0));
    let c = (p - d.picture.xy) / d.picture.zw * d.texels;
    let reach = 2.0 * ratio;
    let lo = vec2<i32>(floor(c - reach));
    let hi = vec2<i32>(ceil(c + reach));
    let last = vec2<i32>(d.texels) - vec2<i32>(1, 1);
    var sum = vec3<f32>(0.0, 0.0, 0.0);
    var total = 0.0;
    for (var y = lo.y; y <= hi.y; y = y + 1) {
        let wy = catmull_rom((f32(y) + 0.5 - c.y) / ratio.y);
        if wy == 0.0 {
            continue;
        }
        for (var x = lo.x; x <= hi.x; x = x + 1) {
            let w = catmull_rom((f32(x) + 0.5 - c.x) / ratio.x) * wy;
            if w == 0.0 {
                continue;
            }
            let texel = clamp(vec2<i32>(x, y), vec2<i32>(0, 0), last);
            sum = sum + textureLoad(tex, texel, 0).rgb * w;
            total = total + w;
        }
    }
    let rgb = clamp(sum / total, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));
    return vec4<f32>(rgb * cov, cov);
}
