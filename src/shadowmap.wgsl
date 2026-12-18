// Appended to preview.wgsl when --shadows map is used (see gpu.rs).
// Pass 1 renders casters into a depth texture seen from the sun (orthographic).
// Pass 2 shades surfaces and samples that texture with 3x3 hardware PCF.
struct LightU {
    vp: mat4x4<f32>,        // world -> light clip (ortho, z in 0..1)
    params: vec4<f32>,      // x: normal offset (m), y: depth bias, z: 1 / resolution
};
@group(0) @binding(3) var shadow_tex: texture_depth_2d;
@group(0) @binding(4) var shadow_samp: sampler_comparison;
@group(0) @binding(5) var<uniform> light_u: LightU;

fn is_caster(g: u32) -> bool {
    return !(g == 0u || g == 10u || g == 11u || g == 13u);
}

@vertex
fn vs_shadow(@builtin(vertex_index) vi_all: u32) -> @builtin(position) vec4<f32> {
    let ii = vi_all / 3u;
    let vi = vi_all % 3u;
    let m = tri_meta[ii];
    if !is_caster(m.y) { return vec4<f32>(0.0, 0.0, 0.0, -1.0); }
    let p = tris[ii * 3u + vi].xyz;
    return light_u.vp * vec4<f32>(p, 1.0);
}

struct VOutSM {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) paint_rgb: vec3<f32>,
    @location(1) @interpolate(flat) grp: u32,
    @location(2) @interpolate(flat) nrm: vec3<f32>,
    @location(3) world: vec3<f32>,
    @location(4) @interpolate(flat) mat: u32,
};

@vertex
fn vs_draw_sm(@builtin(vertex_index) vi_all: u32) -> VOutSM {
    let ii = vi_all / 3u;
    let vi = vi_all % 3u;
    let a = tris[ii * 3u].xyz;
    let b = tris[ii * 3u + 1u].xyz;
    let c = tris[ii * 3u + 2u].xyz;
    let m = tri_meta[ii];
    var p = a;
    if vi == 1u { p = b; }
    if vi == 2u { p = c; }
    var n = cross(b - a, c - a);
    n = n / max(length(n), 1.0e-10);
    if dot(n, a - u.origin.xyz) > 0.0 { n = -n; }
    var o: VOutSM;
    o.pos = project(p);
    o.paint_rgb = paint(m.x);
    o.grp = m.y;
    o.nrm = n;
    o.world = p;
    o.mat = m.z;
    return o;
}

fn shadow_factor(world: vec3<f32>, n: vec3<f32>) -> f32 {
    let wp = world + n * light_u.params.x;
    let lp = light_u.vp * vec4<f32>(wp, 1.0);
    let uv = vec2<f32>(lp.x * 0.5 + 0.5, 0.5 - lp.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || lp.z > 1.0 { return 1.0; }
    let ref_d = lp.z - light_u.params.y;
    let t = light_u.params.z;
    var sum = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            sum += textureSampleCompareLevel(shadow_tex, shadow_samp, uv + vec2<f32>(f32(i), f32(j)) * t, ref_d);
        }
    }
    return sum / 9.0;
}

@fragment
fn fs_surface_sm(v: VOutSM) -> @location(0) vec4<f32> {
    let z = u.forward.w / max(v.pos.z, 1.0e-12);
    var haze = z / (z + u.vertical.w);
    haze = haze * haze * (2.0 - haze);
    if v.grp == 0u { haze = clamp(1.7 * haze, 0.0, 1.0); }
    let nn = normalize(v.nrm);
    let ndl = max(0.0, dot(nn, u.light.xyz));
    let sh = select(1.0, shadow_factor(v.world, nn), ndl > 0.0);
    var col = v.paint_rgb;
    if (v.mat & 0x80000000u) != 0u {
        col = pbr_shade(v.paint_rgb, nn, v.world, v.mat, sh);
    } else {
        col = v.paint_rgb * (0.52 + 0.14 * nn.y + 0.47 * ndl * sh) + vec3<f32>(3.0, 5.0, 8.0);
    }
    return vec4<f32>(floor(mix(col, u.horizon.rgb, haze)) / 255.0, 1.0);
}
