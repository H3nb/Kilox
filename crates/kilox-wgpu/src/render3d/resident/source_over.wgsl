// SPDX-License-Identifier: GPL-3.0-only

fn source_over(src: vec4u, dst: vec4u) -> vec4f {
    // Straight ARGB with the same integer rounding as the CPU compositor.
    let dst_weight = dst.a * (255u - src.a);
    let alpha = src.a * 255u + dst_weight;
    let rgb = (src.rgb * src.a * 255u + dst.rgb * dst_weight + alpha / 2u) / alpha;
    return vec4f(vec3f(rgb), f32((alpha + 127u) / 255u)) / 255.0;
}

fn unpack_argb(color: u32) -> vec4u {
    return vec4u((color >> 16u) & 255u, (color >> 8u) & 255u, color & 255u, color >> 24u);
}
