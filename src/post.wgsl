@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
// x = threshold, y = intensity, z = radius, w = fog strength.
@group(0) @binding(2) var<uniform> params: vec4<f32>;
@group(0) @binding(3) var depth_tex: texture_depth_2d;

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

    // Soft-knee threshold bloom: only light above the threshold accumulates.
    if (params.y > 0.001) {
        let px = params.z / 4.0 / dim;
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
                let w = max(l - params.x, 0.0) / max(l, 0.0001);
                acc = acc + c * w;
                wsum = wsum + w;
            }
        }
        // Sparse wide ring: the halo that the reference has around bright matter.
        let wide = params.z * 3.0 / dim;
        for (var i = 0; i < 8; i = i + 1) {
            let a = f32(i) * 0.7853982;
            let c = textureSampleLevel(
                src,
                samp,
                uv + vec2<f32>(cos(a), sin(a)) * wide,
                0.0,
            ).rgb;
            let l = luma(c);
            let w = max(l - params.x, 0.0) / max(l, 0.0001);
            acc = acc + c * w * 0.5;
            wsum = wsum + w * 0.5;
        }
        base = base + (acc / max(wsum, 0.0001)) * params.y;
    }

    // Depth fog on the composited image; the sky stays untouched.
    if (params.w > 0.001) {
        let d = textureLoad(depth_tex, vec2<i32>(pos.xy), 0);
        if (d > 0.00001) {
            let f = pow(clamp(1.0 - d, 0.0, 1.0), 2.0) * params.w;
            base = mix(base, vec3<f32>(0.020, 0.032, 0.060), clamp(f, 0.0, 1.0));
        }
    }
    return vec4<f32>(base, 1.0);
}
