# Local graphics backend and LCDUI integration boundary

**Status:** unpublished CPU backend experiment. `graphics` and `presentation`
are callable Rust code. They do not bind guest LCDUI classes, invoke
`Canvas.paint`, or establish MIDP, M3G or Mascot Capsule compatibility.
The runtime publication restriction in [issue #30](https://github.com/H3nb/J2ME-VM/issues/30)
remains in force.

## Executable scope

`GraphicsState` retains a black initial RGB color, zero translation, and a
whole-target clip. Translation moves the origin while leaving the physical
clip fixed. Clip queries use the current origin; setting that rectangle
again preserves the clipped pixel set. Empty or negative rectangle extents
draw nothing. Colors discard the high byte; filled pixels are opaque.
`Graphics` borrows the state and an equally sized opaque `Surface` exclusively.
Binding checks the entire destination for opacity. It rejects a raw session
surface containing nonopaque pixels rather than silently rewriting it.

`draw_rgb` supports signed scanline strides, overlapping source rows,
translation, clipping, and optional source-over alpha. Source layout bounds
are checked before any drawing, including for fully clipped destinations.
An empty destination draws nothing. RGB channels use integer
`(source * alpha + destination * (255 - alpha) + 127) / 255`;
this rounding is project policy. Destinations stay opaque.

`draw_image` and `draw_region` compose source ARGB pixels in call order without
using the current drawing color. Regions support all eight MIDP image
transforms, with reflection before clockwise rotation. Anchors position the
transformed bounds; this backend rounds a center offset down for odd extents.
Source bounds, transform values and anchor flags are validated before drawing.
A zero-sized valid region draws nothing; negative sizes are rejected by local
region policy. Clipping preserves the source-to-destination mapping.
Coordinate arithmetic remains widened
through anchoring and translation, including near signed-integer limits.
The Rust borrowing boundary excludes self-drawing. Guest bindings must reject
equal logical image identities as required by `drawRegion`.

`copy_image_area` applies translation to source and destination, validates the
whole source, and clips only the destination. It reuses `Surface::copy_within`
to preserve original source pixels under overlap without a second image buffer.
The operation is exclusively for mutable images; guest admission must enforce
the MIDP `copyArea` prohibition on display targets. The raw Rust drawing borrow
does not itself establish an image/screen identity.

`read_rgb` copies exact logical ARGB words with no drawing translation or clip.
It rejects a region beyond the image, overlapping output scanlines, and array
overflow before changing the output array. Negative scanline strides work.
The stride constraint is checked even for zero-height regions; a valid empty
region performs no array access.
Bounds arithmetic is widened before addition or multiplication. Pixel loops
are bounded by the existing 1,048,576-pixel surface limit.

Cumulative translations must keep every target coordinate representable as
an `i32` relative to the origin. An out-of-range translation leaves both axes
unchanged and reports `TranslationLimit`. This is an explicit local resource
policy; mapping it to a guest outcome requires a separate contract.

The API behavior references are the Oracle-hosted **MIDP 2.0 / JSR 118**
[Graphics class](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
(coordinate system, clipping, image anchors, `translate`, `setColor(int)`,
`fillRect`, `drawRGB`, `drawImage`, `drawRegion`, `copyArea`)
and [Image.getRGB](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html#getRGB(int[],%20int,%20int,%20int,%20int,%20int,%20int)).
The [Sprite transform fields](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html)
define the interoperable transform values; Sprite objects, animation and
collision methods are not implemented here.
The pages carry a 2006 notice; their linked
[API documentation terms](https://docs.oracle.com/javame/license.html)
distinguish internal evaluation from a conditional compliant-implementation
grant. The terms were inspected without submitting an acceptance form or
retrieving a gated archive. This experiment does not establish an applicable
implementation/distribution grant or settle the final MIDP-version clauses.
No third-party implementation, sample program, SDK class, or artwork is used.

## Logical dimensions, render resolution, and presentation

- **Logical size** defines guest Canvas/image coordinates, exact image readback,
  pixel collisions, and input coordinates.
- **Render resolution** is the size at which a renderer actually rasterizes
  its target. It can differ from logical size only when that renderer supports
  that distinction. Enlarging a finished logical raster is upscaling.
- **Output size** is the presentation viewport after filtering/upscaling.

The current CPU graphics backend rasterizes at logical resolution.
`Presentation` accepts a supplied frame at an explicit render resolution and
produces a separate nearest-neighbor output. It never creates higher-resolution
scene detail. Input maps directly from output to logical coordinates and does
not depend on render resolution. Points outside the viewport are rejected.
The caller handles letterboxing and converts window coordinates to the
viewport first. All three sizes are bounded by the existing surface budget.

Shader filtering and a renderer capable of a distinct render resolution
remain unimplemented. Host shader/GPU resources, output images and filter
history would be reconstructable presentation state. They must not become
durable guest identities or inputs to logical image readback. Presenting an
unchanged frame, resizing output, and input coordinate conversion have no
scheduler or clock dependency. They cannot advance guest time during pause.

## Integration and composition

The integrator can use `GraphicsState::new`, `Graphics::bind`, and `read_rgb`
without changing the interpreter. A guest binding still needs runtime-owned
image/screen identities, mutable/immutable image rules, arrays, method admission
and errors, retained Graphics state, and the Canvas callback lifetime. Equal
dimensions do not establish target identity; the embedding must bind each
Graphics state to its owning target. A screen painting borrow is valid only
for its paint activation. A mutable-image Graphics state must survive between
calls and must not be reset by every native invocation.

CPU drawing is synchronous and readback sees all preceding writes. Future
M3G or Mascot Capsule calls must compose in guest call order into the selected
image/screen target, respecting that target's ownership. Before a CPU readback
or subsequent CPU draw, a GPU backend must resolve prior target writes. A
distinct-resolution render target needs an explicit logical readback policy
before admission. No 3D/vendor API, render graph, backend trait, or GPU crate
is introduced by this increment.

The existing session checkpoint captures its raw surface. It **does not**
capture these newly introduced drawing states, multiple image targets, or
presentation settings. Guest integration must extend the owning session codec
with versioned, bounded target/state records, stage and validate them before
mutation, and then prove continuation in a different process. Restore/resize
must invalidate host render caches and recreate them from retained logical
state; native texture IDs and pending unowned work cannot enter that codec.
Host pause/speed settings remain governed by the existing session contract.

## Reproduction and limits

`cargo test --locked --test graphics_tests --test image_drawing_tests --test presentation_tests` exercises
pixels, clip/translation, alpha, signed layouts, atomic rejection, distinct
render/output sizes, input mapping and transformed image composition. These
are original Rust tests, with no guest JAR or third-party sample. The following
writes an original 96x64 CPU raster at 384x256 output and checks logical
readback/input mapping. That output is upscaled, not higher-resolution
rasterization. Neither command is evidence that a MIDlet or commercial game ran.

```sh
cargo run --locked --example graphics_probe -- output.ppm
```

Fonts, lines/arcs, PNG decoding, Canvas/display lifecycle,
guest event dispatch, M3G, Mascot Capsule, shaders and graphics-state checkpoint
integration remain outside this increment.
