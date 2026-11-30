// SPDX-License-Identifier: GPL-3.0-only
//! Column-major 4x4 matrix and 3D vector math following OpenGL / M3G conventions.

use kilox_host::IDENTITY_MATRIX;

/// Multiplies two column-major 4x4 matrices (`lhs * rhs`).
pub fn mat4_mul(lhs: &[f32; 16], rhs: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        let r0 = rhs[col * 4];
        let r1 = rhs[col * 4 + 1];
        let r2 = rhs[col * 4 + 2];
        let r3 = rhs[col * 4 + 3];
        for row in 0..4 {
            out[col * 4 + row] =
                lhs[row] * r0 + lhs[4 + row] * r1 + lhs[8 + row] * r2 + lhs[12 + row] * r3;
        }
    }
    out
}

/// Multiplies a column-major 4x4 matrix by a 4D column vector.
pub fn mat4_mul_vec4(m: &[f32; 16], v: [f32; 4]) -> [f32; 4] {
    [
        m[0] * v[0] + m[4] * v[1] + m[8] * v[2] + m[12] * v[3],
        m[1] * v[0] + m[5] * v[1] + m[9] * v[2] + m[13] * v[3],
        m[2] * v[0] + m[6] * v[1] + m[10] * v[2] + m[14] * v[3],
        m[3] * v[0] + m[7] * v[1] + m[11] * v[2] + m[15] * v[3],
    ]
}

/// Transforms a 3D point `(x, y, z, 1.0)` by a column-major 4x4 matrix.
pub fn mat4_mul_point3(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    mat4_mul_vec4(m, [p[0], p[1], p[2], 1.0])
}

/// Transforms a 3D vector by a column-major 3x3 matrix.
pub fn mat3_mul_vec3(m: &[f32; 9], v: [f32; 3]) -> [f32; 3] {
    [
        m[0] * v[0] + m[3] * v[1] + m[6] * v[2],
        m[1] * v[0] + m[4] * v[1] + m[7] * v[2],
        m[2] * v[0] + m[5] * v[1] + m[8] * v[2],
    ]
}

/// Computes the column-major 3x3 normal matrix: inverse-transpose of the upper-left
/// 3x3 block of `model_view`. Falls back to the upper-left 3x3 if singular.
pub fn normal_matrix_from_mat4(m: &[f32; 16]) -> [f32; 9] {
    let a00 = m[0];
    let a10 = m[1];
    let a20 = m[2];
    let a01 = m[4];
    let a11 = m[5];
    let a21 = m[6];
    let a02 = m[8];
    let a12 = m[9];
    let a22 = m[10];

    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;

    let c10 = -(a01 * a22 - a02 * a21);
    let c11 = a00 * a22 - a02 * a20;
    let c12 = -(a00 * a21 - a01 * a20);

    let c20 = a01 * a12 - a02 * a11;
    let c21 = -(a00 * a12 - a02 * a10);
    let c22 = a00 * a11 - a01 * a10;

    let det = a00 * c00 + a01 * c01 + a02 * c02;
    if !det.is_finite() || det.abs() < 1e-12 {
        return [a00, a10, a20, a01, a11, a21, a02, a12, a22];
    }
    let inv_det = 1.0 / det;
    // The inverse-transpose of A is simply the cofactor matrix divided by det(A).
    // Stored column-major: column j holds cofactors (c0j, c1j, c2j).
    [
        c00 * inv_det,
        c10 * inv_det,
        c20 * inv_det,
        c01 * inv_det,
        c11 * inv_det,
        c21 * inv_det,
        c02 * inv_det,
        c12 * inv_det,
        c22 * inv_det,
    ]
}

/// Right-handed OpenGL / M3G perspective projection matrix (`z_ndc in [-1, 1]`).
pub fn mat4_perspective(fovy_deg: f32, aspect: f32, near: f32, far: f32) -> [f32; 16] {
    let half_rad = (fovy_deg * 0.5).to_radians();
    let f = 1.0 / half_rad.tan();
    let inv_depth = 1.0 / (near - far);
    [
        f / aspect,
        0.0,
        0.0,
        0.0,
        0.0,
        f,
        0.0,
        0.0,
        0.0,
        0.0,
        (far + near) * inv_depth,
        -1.0,
        0.0,
        0.0,
        (2.0 * far * near) * inv_depth,
        0.0,
    ]
}

/// Right-handed OpenGL / M3G orthographic projection matrix (`z_ndc in [-1, 1]`).
pub fn mat4_ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> [f32; 16] {
    let rl = right - left;
    let tb = top - bottom;
    let fn_ = far - near;
    [
        2.0 / rl,
        0.0,
        0.0,
        0.0,
        0.0,
        2.0 / tb,
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 / fn_,
        0.0,
        -(right + left) / rl,
        -(top + bottom) / tb,
        -(far + near) / fn_,
        1.0,
    ]
}

pub fn mat4_translate(tx: f32, ty: f32, tz: f32) -> [f32; 16] {
    let mut m = IDENTITY_MATRIX;
    m[12] = tx;
    m[13] = ty;
    m[14] = tz;
    m
}

pub fn mat4_scale(sx: f32, sy: f32, sz: f32) -> [f32; 16] {
    let mut m = IDENTITY_MATRIX;
    m[0] = sx;
    m[5] = sy;
    m[10] = sz;
    m
}

/// Rotation matrix around arbitrary axis `(ax, ay, az)` by `angle_deg` degrees.
pub fn mat4_rotate(angle_deg: f32, ax: f32, ay: f32, az: f32) -> [f32; 16] {
    let [x, y, z] = vec3_normalize([ax, ay, az]);
    if x == 0.0 && y == 0.0 && z == 0.0 {
        return IDENTITY_MATRIX;
    }
    let rad = angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let t = 1.0 - c;
    [
        t * x * x + c,
        t * x * y + s * z,
        t * x * z - s * y,
        0.0,
        t * x * y - s * z,
        t * y * y + c,
        t * y * z + s * x,
        0.0,
        t * x * z + s * y,
        t * y * z - s * x,
        t * z * z + c,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

#[inline]
pub fn vec3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn vec3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn vec3_scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
pub fn vec3_length(v: [f32; 3]) -> f32 {
    vec3_dot(v, v).sqrt()
}

#[inline]
pub fn vec3_normalize(v: [f32; 3]) -> [f32; 3] {
    let len_sq = vec3_dot(v, v);
    if len_sq > 1e-24 && len_sq.is_finite() {
        let inv = len_sq.sqrt().recip();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        [0.0, 0.0, 0.0]
    }
}

#[inline]
pub fn clamp01(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_matrix_inverts_and_transposes_non_uniform_scale() {
        let m = mat4_scale(2.0, 4.0, 0.5);
        let n = normal_matrix_from_mat4(&m);
        let out = mat3_mul_vec3(&n, [2.0, 4.0, 0.5]);
        assert!((out[0] - 1.0).abs() < 1e-5);
        assert!((out[1] - 1.0).abs() < 1e-5);
        assert!((out[2] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn perspective_maps_near_and_far_planes_to_ndc_z_bounds() {
        let p = mat4_perspective(90.0, 1.0, 1.0, 11.0);
        let near = mat4_mul_point3(&p, [0.0, 0.0, -1.0]);
        let far = mat4_mul_point3(&p, [0.0, 0.0, -11.0]);
        assert!((near[2] / near[3] - (-1.0)).abs() < 1e-5);
        assert!((far[2] / far[3] - 1.0).abs() < 1e-5);
    }
}
