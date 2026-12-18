// WGSL port of engine/preview.hlsl. One draw call, 3 vertices per triangle.
// Output format is Rgba8Unorm, so values are already display-space (floor(x)/255).
struct U {
    origin: vec4<f32>,      // eye.xyz, neutral depth
    forward: vec4<f32>,     // direction.xyz, near
    horizontal: vec4<f32>,  // right.xyz, focal length in pixels
    vertical: vec4<f32>,    // up.xyz, fog distance
    light: vec4<f32>,       // normalized sun.xyz, shadow flag
    horizon: vec4<f32>,     // low.rgb, width
    zenith: vec4<f32>,      // high.rgb, height
    settings: vec4<u32>,    // pass, shadow draw, reserved, reserved
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> tris: array<vec4<f32>>;   // 3 per triangle: a, b, c
@group(0) @binding(2) var<storage, read> tri_meta: array<vec4<u32>>;   // paint, group, material, reserved

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) rgb: vec3<f32>,
    @location(1) @interpolate(flat) grp: u32,
    @location(2) @interpolate(linear) weights: vec3<f32>,
    @location(3) @interpolate(flat) normal: vec3<f32>,
    @location(4) @interpolate(linear) world: vec3<f32>,
    @location(5) @interpolate(flat) mat: u32,
};

fn paint(k: u32) -> vec3<f32> {
    return vec3<f32>(f32((k >> 16u) & 255u), f32((k >> 8u) & 255u), f32(k & 255u));
}

fn project(p: vec3<f32>) -> vec4<f32> {
    let d = p - u.origin.xyz;
    let z = dot(d, u.forward.xyz);
    var pxy = vec2<f32>(dot(d, u.horizontal.xyz), dot(d, u.vertical.xyz)) * u.horizontal.w;
    pxy = pxy + vec2<f32>(0.5, -0.5) * z;
    return vec4<f32>(pxy * 2.0 / vec2<f32>(u.horizon.w, u.zenith.w), u.forward.w, z);
}

fn cast_shadow(p: vec3<f32>) -> vec3<f32> {
    return p - u.light.xyz * (p.y / u.light.y) + vec3<f32>(0.0, 0.004, 0.0);
}

fn too_near(p: vec3<f32>) -> bool {
    return dot(cast_shadow(p) - u.origin.xyz, u.forward.xyz) < u.forward.w;
}

// Cook-Torrance metallic/roughness shading shared with the CPU rasteriser.
// `paint_rgb` is 0..255; returns 0..255. Bit 31 of `mat` enables this path.
fn pbr_shade(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>, mat: u32, shadow: f32) -> vec3<f32> {
    let albedo = base / 255.0;
    let rough = clamp(f32(mat & 255u) / 255.0, 0.045, 1.0);
    let metal = clamp(f32((mat >> 8u) & 255u) / 255.0, 0.0, 1.0);
    let emis = clamp(f32((mat >> 16u) & 255u) / 255.0, 0.0, 1.0);
    let l = normalize(u.light.xyz);
    let view = normalize(u.origin.xyz - world);
    let light = vec3<f32>(1.72, 1.64, 1.50);
    let ndl = max(dot(n, l), 0.0);
    let ndv = max(dot(n, view), 1.0e-4);
    let h = normalize(l + view);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(view, h), 0.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metal);
    let fres = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - vdh, 5.0);
    let a = rough * rough;
    let a2 = a * a;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    let d = a2 / max(3.14159265 * denom * denom, 1.0e-7);
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let g1l = ndl / max(ndl * (1.0 - k) + k, 1.0e-6);
    let g1v = ndv / max(ndv * (1.0 - k) + k, 1.0e-6);
    let spec = fres * (d * g1l * g1v / max(4.0 * ndl * ndv, 1.0e-5) * ndl);
    let diffuse = albedo * (1.0 - metal) * (ndl / 3.14159265);
    let direct = (diffuse + spec) * light * shadow;
    let env = mix(u.horizon.rgb, u.zenith.rgb, clamp(0.5 + 0.5 * n.y, 0.0, 1.0)) / 255.0;
    let amb_diff = albedo * (1.0 - metal) * env * 0.44;
    let r = n * (2.0 * ndv) - view;
    let refl = mix(u.horizon.rgb, u.zenith.rgb, clamp(0.5 + 0.5 * r.y, 0.0, 1.0)) / 255.0;
    let fres_amb = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - ndv, 5.0);
    let amb_spec = fres_amb * refl * (0.58 * (1.0 - rough * 0.45));
    let glow = albedo * (emis * 1.55);
    return (direct + amb_diff + amb_spec + glow) * 255.0;
}

@vertex
fn vs_draw(@builtin(vertex_index) vi_all: u32) -> VOut {
    // One non-instanced draw of 3 * N vertices: triangle = vi_all / 3, corner = vi_all % 3.
    let ii = vi_all / 3u;
    let vi = vi_all % 3u;
    let a = tris[ii * 3u].xyz;
    let b = tris[ii * 3u + 1u].xyz;
    let c = tris[ii * 3u + 2u].xyz;
    let m = tri_meta[ii];
    var o: VOut;
    var p = a;
    o.weights = vec3<f32>(1.0, 0.0, 0.0);
    if vi == 1u { p = b; o.weights = vec3<f32>(0.0, 1.0, 0.0); }
    if vi == 2u { p = c; o.weights = vec3<f32>(0.0, 0.0, 1.0); }
    o.grp = m.y;
    o.mat = m.z;
    o.world = p;
    var n = cross(b - a, c - a);
    n = n / max(length(n), 1.0e-10);
    if dot(n, a - u.origin.xyz) > 0.0 { n = -n; }
    o.normal = n;
    o.rgb = paint(m.x);
    if u.settings.y != 0u {
        o.grp = 0u;
        o.rgb = vec3<f32>(74.0, 73.0, 76.0);
        var reject = m.y <= 1u || m.y == 11u || m.y == 10u || m.y == 13u || a.y > 9.0 || a.y < 0.015;
        reject = reject || too_near(a) || too_near(b) || too_near(c);
        if reject {
            o.pos = vec4<f32>(0.0, 0.0, 0.0, -1.0);
        } else {
            o.pos = project(cast_shadow(p));
        }
    } else {
        o.pos = project(p);
        // Emissive overlay writes a near depth, so post fog treats it as in front.
        if m.y == 14u {
            o.pos.z = o.pos.w * 0.9999;
        }
    }
    return o;
}

@vertex
fn vs_screen(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(select(-1.0, 3.0, vi == 2u), select(-1.0, 3.0, vi == 1u), 0.0, 1.0);
}

@fragment
fn fs_sky(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    if u.settings.x == 1u { return vec4<f32>(0.043, 0.064, 0.081, 1.0); }
    if u.settings.x > 1u { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let pix = p.xy - 0.5 - 0.5 * vec2<f32>(u.horizon.w, u.zenith.w);
    let a = u.forward.y + (u.horizontal.y * pix.x - u.vertical.y * pix.y) / u.horizontal.w;
    return vec4<f32>(floor(mix(u.horizon.rgb, u.zenith.rgb, clamp(a * 1.8, 0.0, 1.0))) / 255.0, 1.0);
}

fn matte(g: u32) -> vec3<f32> {
    if g == 0u || g == 11u { return vec3<f32>(0.0, 0.0, 0.0); }
    if g == 1u { return vec3<f32>(0.10, 0.15, 0.20); }
    if g == 2u || g == 3u { return vec3<f32>(0.86, 0.28, 0.17); }
    if g >= 4u && g <= 7u { return vec3<f32>(1.0, 0.795, 0.425); }
    if g == 8u { return vec3<f32>(0.16, 0.85, 0.83); }
    if g == 9u { return vec3<f32>(0.18, 0.47, 0.74); }
    if g == 10u || g == 14u { return vec3<f32>(0.51, 0.30, 0.64); }
    if g == 12u { return vec3<f32>(0.32, 0.58, 0.67); }
    return vec3<f32>(0.94, 0.46, 0.13);
}

@fragment
fn fs_surface(v: VOut) -> @location(0) vec4<f32> {
    // Derivatives first, in uniform control flow.
    let w = v.weights / max(fwidth(v.weights), vec3<f32>(0.000001));
    let z = u.forward.w / max(v.pos.z, 1.0e-12);
    var haze = z / (z + u.vertical.w);
    haze = haze * haze * (2.0 - haze);
    if v.grp == 0u { haze = clamp(1.7 * haze, 0.0, 1.0); }
    let layer = u.settings.x;
    if layer == 1u {
        let d = min(w.x, min(w.y, w.z));
        let actor = v.grp >= 2u && v.grp <= 9u;
        let near_fade = 1.0 - smoothstep(1.5, 6.0, z / u.origin.w);
        var edge = 0.72;
        var strength = 0.58;
        var lines = vec3<f32>(0.28, 0.46, 0.53);
        if actor {
            edge = 1.15;
            strength = 0.87;
            lines = mix(matte(v.grp), vec3<f32>(0.93, 0.96, 1.0), 0.47);
        }
        let a = (1.0 - smoothstep(0.10, edge, d)) * (0.06 + 0.94 * near_fade);
        let ink = mix(vec3<f32>(0.025, 0.049, 0.059), vec3<f32>(0.063, 0.109, 0.125), clamp(v.rgb.r / 235.0, 0.0, 1.0));
        return vec4<f32>(mix(ink, lines, strength * a), 1.0);
    }
    if layer == 2u {
        let k = 1.0 / (1.0 + pow(abs(z / (u.origin.w * 1.07)), 2.4));
        return vec4<f32>(k, k, k, 1.0);
    }
    if layer == 3u { return vec4<f32>(matte(v.grp), 1.0); }
    if layer == 4u { return vec4<f32>(v.normal * 0.5 + 0.5, 1.0); }
    if u.settings.y != 0u {
        return vec4<f32>(floor(mix(v.rgb, u.horizon.rgb, haze)) / 255.0, 1.0);
    }
    var col = v.rgb;
    if (v.mat & 0x80000000u) != 0u {
        col = pbr_shade(v.rgb, v.normal, v.world, v.mat, 1.0);
    } else {
        let ndl = max(0.0, dot(v.normal, u.light.xyz));
        col = v.rgb * (0.52 + 0.14 * v.normal.y + 0.47 * ndl) + vec3<f32>(3.0, 5.0, 8.0);
    }
    return vec4<f32>(floor(mix(col, u.horizon.rgb, haze)) / 255.0, 1.0);
}
