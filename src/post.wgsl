@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
// p0: x = threshold, y = intensity, z = radius, w = fog strength.
// p1: x = light-shaft strength, yz = sun screen position, w = grade strength.
// p2: rgb = ambient fog colour, w = height falloff scale.
// p3: x = DoF focus metres, y = DoF strength, z = enabled flag.
struct PostParams {
    p0: vec4<f32>,
    p1: vec4<f32>,
    p2: vec4<f32>,
    p3: vec4<f32>,
};
@group(0) @binding(2) var<uniform> params: PostParams;
@group(0) @binding(3) var depth_tex: texture_depth_2d;
// eye.xyz + near, forward.xyz + far_fog, right.xyz + focal, up.xyz + layer,
// sun.xyz, horizon.rgb, zenith.rgb.
struct CamPost {
    eye_near: vec4<f32>,
    forward_far: vec4<f32>,
    right_focal: vec4<f32>,
    up: vec4<f32>,
    sun: vec4<f32>,
    horizon: vec4<f32>,
    zenith: vec4<f32>,
};
@group(0) @binding(4) var<uniform> cam: CamPost;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(select(-1.0, 3.0, vi == 2u), select(-1.0, 3.0, vi == 1u), 0.0, 1.0);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dim = vec2<f32>(textureDimensions(src));
    let uv = pos.xy / dim;
    var base = textureSampleLevel(src, samp, uv, 0.0).rgb;
    let p = params.p0;

    // Soft-knee threshold bloom: only light above the threshold accumulates.
    if (p.y > 0.001) {
        let px = p.z / 4.0 / dim;
        var acc = vec3<f32>(0.0);
        var wsum = 0.0;
        for (var y = -4; y <= 4; y = y + 1) {
            for (var x = -4; x <= 4; x = x + 1) {
                let c = textureSampleLevel(
                    src,
                    samp,
                    uv + vec2<f32>(f32(x), f32(y)) * px,
                    0.0,
                ).rgb;
                let l = luma(c);
                let w = max(l - p.x, 0.0) / max(l, 0.0001);
                acc = acc + c * w;
                wsum = wsum + w;
            }
        }
        // Sparse wide ring: the halo that the reference has around bright matter.
        let wide = p.z * 3.0 / dim;
        for (var i = 0; i < 8; i = i + 1) {
            let a = f32(i) * 0.7853982;
            let c = textureSampleLevel(
                src,
                samp,
                uv + vec2<f32>(cos(a), sin(a)) * wide,
                0.0,
            ).rgb;
            let l = luma(c);
            let w = max(l - p.x, 0.0) / max(l, 0.0001);
            acc = acc + c * w * 0.5;
            wsum = wsum + w * 0.5;
        }
        base = base + (acc / max(wsum, 0.0001)) * p.y;
    }

    // Screen-space volumetric light shafts: march from each pixel toward the
    // sun and scatter the bright scene light along the ray, occluded by depth.
    if (params.p1.x > 0.001) {
        let light = clamp(params.p1.yz, vec2<f32>(0.02), vec2<f32>(0.98));
        let delta = light - uv;
        var shaft = vec3<f32>(0.0);
        var weight = 0.0;
        let max_xy = vec2<i32>(dim) - vec2<i32>(1);
        for (var i = 0; i < 14; i = i + 1) {
            let st = f32(i) / 13.0;
            let suv = clamp(uv + delta * st * 0.88, vec2<f32>(0.0), vec2<f32>(1.0));
            let c = textureSampleLevel(src, samp, suv, 0.0).rgb;
            let l = luma(c);
            let bright = max(l - p.x, 0.0);
            let d = textureLoad(
                depth_tex,
                clamp(vec2<i32>(suv * dim), vec2<i32>(0), max_xy),
                0,
            );
            let sky = select(0.25, 1.0, d <= 0.00001);
            let tap = bright * (1.0 - 0.55 * st) * sky;
            shaft = shaft + c * tap;
            weight = weight + tap;
        }
        if (weight > 0.0001) {
            base = base + (shaft / max(weight, 0.0001)) * params.p1.x * 0.35;
        }
    }

    // World-space volumetric height fog: single scattering toward the sun along
    // the camera ray up to the depth buffer, with Henyey-Greenstein phase and
    // exponential extinction. Only the shaded pass is fogged.
    if (p.w > 0.001 && cam.up.w < 0.5) {
        let pix = pos.xy;
        let focal = max(cam.right_focal.w, 1.0);
        let sx = (pix.x - dim.x * 0.5) / focal;
        let sy = (dim.y * 0.5 - pix.y) / focal;
        let ray = normalize(cam.forward_far.xyz + cam.right_focal.xyz * sx + cam.up.xyz * sy);
        let near = cam.eye_near.w;
        let d = textureLoad(depth_tex, vec2<i32>(pos.xy), 0);
        let max_t = select(
            min(cam.forward_far.w * 2.0, 90.0),
            min(near / max(d, 1.0e-6), 90.0),
            d > 0.00001,
        );
        let steps = 24;
        let dt = max_t / f32(steps);
        let falloff = max(params.p2.w * 0.125, 0.05);
        let sigma_scale = p.w * 0.085;
        let g = 0.55;
        let cos_t = dot(ray, cam.sun.xyz);
        let hg = (1.0 - g * g) / max(4.0 * 3.14159265 * pow(max(1.0 + g * g - 2.0 * g * cos_t, 1.0e-4), 1.5), 1.0e-4);
        let sun_col = vec3<f32>(1.0, 0.94, 0.86);
        let amb = mix(cam.horizon.rgb, cam.zenith.rgb, 0.35) / 255.0 * 0.55 + params.p2.rgb * 0.32;
        var trans = 1.0;
        var scat = vec3<f32>(0.0);
        for (var i = 0; i < steps; i = i + 1) {
            let t = (f32(i) + 0.5) * dt;
            let pnt = cam.eye_near.xyz + ray * t;
            let height = select(1.0, exp(-max(pnt.y, 0.0) * falloff), pnt.y > 0.0);
            let step = sigma_scale * height * dt;
            scat = scat + trans * step * (sun_col * hg + amb);
            trans = trans * exp(-step);
        }
        base = base * trans + scat;
    }

    // Depth of field: 16-tap golden-angle bokeh disc whose radius depends on
    // distance from the focus plane (the same CoC curve as the CPU rasteriser).
    if (params.p3.z > 0.5) {
        let d = textureLoad(depth_tex, vec2<i32>(pos.xy), 0);
        let z = select(
            cam.forward_far.w * 4.0,
            cam.eye_near.w / max(d, 1.0e-6),
            d > 0.00001,
        );
        let ratio = clamp(abs(1.0 - params.p3.x / max(z, 0.05)), 0.0, 1.5);
        let radius = clamp(params.p3.y * ratio, 0.0, 1.0) * min(dim.x, dim.y) * 0.018;
        if (radius > 0.5) {
            var acc = vec3<f32>(0.0);
            for (var i = 0; i < 16; i = i + 1) {
                let t = (f32(i) + 0.5) / 16.0;
                let r = radius * sqrt(t);
                let ang = f32(i) * 2.399963229728653;
                let suv = clamp(
                    uv + vec2<f32>(cos(ang), sin(ang)) * r / dim,
                    vec2<f32>(0.0),
                    vec2<f32>(1.0),
                );
                acc = acc + textureSampleLevel(src, samp, suv, 0.0).rgb;
            }
            base = acc / 16.0;
        }
    }

    // Cinematic finish: gentle filmic shoulder, teal/orange split tone and a
    // soft vignette. The scene keeps its authored colours; only extremes roll off.
    let grade = params.p1.w;
    if (grade > 0.001) {
        let l = luma(base);
        let sat = mix(vec3<f32>(l), base, 1.06);
        let shadows = vec3<f32>(-0.008, 0.002, 0.016) * (1.0 - smoothstep(0.0, 0.55, l));
        let highlights = vec3<f32>(0.018, 0.008, -0.012) * smoothstep(0.45, 1.0, l);
        base = sat + (shadows + highlights) * grade;
        let x = max(base, vec3<f32>(0.0)) * 1.04;
        let mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        base = mix(base, mapped, 0.72 * grade);
        let centered = (uv - vec2<f32>(0.5)) * vec2<f32>(1.15, 1.5);
        let vig = 1.0 - 0.18 * pow(clamp(length(centered), 0.0, 1.0), 2.4);
        base = base * mix(1.0, vig, grade);
    }
    return vec4<f32>(clamp(base, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
