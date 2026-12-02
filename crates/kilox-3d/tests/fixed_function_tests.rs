// SPDX-License-Identifier: GPL-3.0-only

#[path = "support/fixed_function.rs"]
mod fixed_function;

use kilox_3d::SoftwareRenderer3d;

#[test]
fn homogeneous_clipping_winding_and_interpolation() {
    fixed_function::geometry(&mut SoftwareRenderer3d::new());
    fixed_function::lines(&mut SoftwareRenderer3d::new());
}

#[test]
fn viewport_scissor_clear_and_fragment_operations() {
    fixed_function::fragments(&mut SoftwareRenderer3d::new(), true);
    fixed_function::fog(&mut SoftwareRenderer3d::new());
}

#[test]
fn sampler_and_projective_mipmaps() {
    fixed_function::textures(&mut SoftwareRenderer3d::new());
}
