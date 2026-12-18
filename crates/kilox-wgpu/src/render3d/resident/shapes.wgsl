// SPDX-License-Identifier: GPL-3.0-only

fn line_hit(p: vec2f, a: vec2f, b: vec2f, dotted: bool) -> bool {
    let steep = abs(b.y - a.y) > abs(b.x - a.x);
    let q = select(p, p.yx, steep);
    let u = select(a, a.yx, steep);
    let v = select(b, b.yx, steep);
    let start = select(u, v, u.x > v.x);
    let end = select(v, u, u.x > v.x);
    let offset = q.x - start.x;
    if offset < -0.5 || q.x >= end.x + 0.5 {
        return false;
    }
    let t = clamp(offset / max(end.x - start.x, 1.0), 0.0, 1.0);
    let minor = q.y - mix(start.y, end.y, t);
    return minor >= -0.5 && minor < 0.5 && (!dotted || i32(floor(offset + 0.5)) % 2 == 0);
}

fn cross2(a: vec2f, b: vec2f) -> f32 {
    return a.x * b.y - a.y * b.x;
}

fn inside_round(p: vec2f, size: vec2f, radius: vec2f) -> bool {
    if any(p < vec2f(0.0)) || any(p >= size) {
        return false;
    }
    if any(radius == vec2f(0.0)) {
        return true;
    }
    let edge = min(p, size - p);
    let corner = max(radius - edge, vec2f(0.0)) / radius;
    return dot(corner, corner) <= 1.0;
}

// First covered logical pixel in a rounded row, matching rounded_row_cut.
fn rounded_cut(edge: f32, r: vec2f) -> f32 {
    let t = max(0.0, 1.0 - (edge + 0.5) / r.y);
    let inset = r.x * (1.0 - sqrt(max(0.0, 1.0 - t * t)));
    return min(floor(r.x), ceil(inset - 0.5));
}

fn ellipse(p: vec2f, diameter: vec2f) -> vec2f {
    return (2.0 * p / diameter - 1.0) * vec2f(1.0, -1.0);
}

fn ellipse_hit(p: vec2f, diameter: vec2f) -> bool {
    let q = ellipse(p, diameter);
    return dot(q, q) <= 1.0;
}

fn covers_shape(mode: u32, flags: u32, p: vec2f, bounds: vec4f, detail: vec4f) -> bool {
    let q = p - bounds.xy;
    let size = bounds.zw;
    let dx = vec2f(1.0, 0.0);
    let dy = vec2f(0.0, 1.0);
    switch mode {
        case 4u: { return true; }
        case 5u: {
            let x = i32(floor(q.x));
            let y = i32(floor(q.y));
            let horizontal = (q.y < 1.0 || q.y >= size.y - 1.0) && (flags == 0u || x % 2 == 0);
            let vertical = (q.x < 1.0 || q.x >= size.x - 1.0) && (flags == 0u || y % 2 == 0);
            if size.y == 1.0 { return horizontal; }
            if size.x == 1.0 { return vertical; }
            return horizontal || vertical;
        }
        case 6u: { return line_hit(p, bounds.xy, bounds.zw, flags != 0u); }
        case 7u: {
            let a = bounds.xy;
            let b = bounds.zw;
            let c = detail.xy;
            let ab = cross2(b - a, p - a);
            let bc = cross2(c - b, p - b);
            let ca = cross2(a - c, p - c);
            let inside = flags != 0u && cross2(b - a, c - a) != 0.0 &&
                ((ab >= 0.0 && bc >= 0.0 && ca >= 0.0) || (ab <= 0.0 && bc <= 0.0 && ca <= 0.0));
            return inside || line_hit(p, a, b, false) || line_hit(p, b, c, false) || line_hit(p, c, a, false);
        }
        case 8u, 9u: {
            let r = detail.xy;
            if !inside_round(q, size, r) { return false; }
            if mode == 8u { return true; }
            let border = !inside_round(q - dx, size, r) || !inside_round(q + dx, size, r) ||
                !inside_round(q - dy, size, r) || !inside_round(q + dy, size, r);
            if !border { return false; }
            if flags == 0u { return true; }
            let ix = i32(floor(q.x));
            let iy = i32(floor(q.y));
            let row = min(floor(q.y), size.y - 1.0 - floor(q.y));
            if row == 0.0 { return (ix & 1) == 0; }
            let horizontal = rounded_cut(row - 1.0, r) > rounded_cut(row, r) + 1.0;
            return (select(iy, ix, horizontal) & 1) == 0;
        }
        default: {
            let e = ellipse(q, size);
            let start = cross2(detail.xy, e);
            let end = cross2(e, detail.zw);
            let sector_mode = flags & 3u;
            let sector = sector_mode == 0u || (sector_mode == 1u && start >= 0.0 && end >= 0.0) ||
                (sector_mode == 2u && (start >= 0.0 || end >= 0.0));
            if !sector || dot(e, e) > 1.0 { return false; }
            if mode == 10u { return true; }
            let border = !ellipse_hit(q - dx, size) || !ellipse_hit(q + dx, size) ||
                !ellipse_hit(q - dy, size) || !ellipse_hit(q + dy, size);
            if !border { return false; }
            if (flags & 4u) == 0u { return true; }
            // Phase follows the tangent at the logical pixel, independent of HD scale.
            let cell = floor(q);
            let span = size - vec2f(1.0);
            let normal = abs(2.0 * cell - span) * span.yx * span.yx;
            let major = select(i32(cell.x), i32(cell.y), normal.x >= normal.y);
            return (major & 1) == 0;
        }
    }
}

fn blit_source(p: vec2i, source_size: vec2i, transform: u32) -> vec2i {
    var source = p;
    switch transform & 3u {
        case 1u: { source = vec2i(p.y, source_size.y - 1 - p.x); }
        case 2u: { source = source_size - 1 - p; }
        case 3u: { source = vec2i(source_size.x - 1 - p.y, p.x); }
        default: {}
    }
    if transform >= 4u { source.x = source_size.x - 1 - source.x; }
    return source;
}
