# Local graphics backend and LCDUI integration boundary

**Status:** unpublished CPU backend and bounded offscreen LCDUI binding.
`graphics` and `presentation` are callable Rust code; the execution heap also
binds the Image/Graphics subset below. Canvas/display dispatch remains open.
This does not establish MIDP, Nokia UI, M3G or Mascot Capsule compatibility.
The runtime publication restriction in [issue #30](https://github.com/H3nb/J2ME-VM/issues/30)
remains in force.

## Executable scope

`GraphicsState` retains a black initial RGB color, zero translation, and a
whole-target clip. Translation moves the origin while leaving the physical
clip fixed. Clip queries use the current origin; setting that rectangle
again preserves the clipped pixel set. Empty or negative rectangle extents
draw nothing. LCDUI color setters discard the high byte and restore full
opacity. `set_rgb` and `set_gray_scale` validate components before mutation.
`Graphics` borrows the state and an equally sized `Surface` exclusively.
Binding checks the entire destination for opacity. It rejects a raw session
surface containing nonopaque pixels rather than silently rewriting it. The
image-owner path below separately admits mutable Nokia ARGB targets.

`draw_rgb` supports signed scanline strides, overlapping source rows,
translation, clipping, and optional source-over alpha. Source layout bounds
are checked before any drawing, including for fully clipped destinations.
An empty destination draws nothing. RGB channels use integer
`(source * alpha + destination * (255 - alpha) + 127) / 255`;
this rounding is project policy. Opaque destinations stay opaque.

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
Nonopaque source pixels are refused with `UnsupportedAlphaCopy`: MIDP defines
an exact copy for opaque mutable images, while the applicable copy semantics
for Nokia's transparent mutable extension remain unresolved in this subset.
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
`fillRect`, `drawLine`, `drawRect`, `drawRGB`, `drawImage`, `drawRegion`, `copyArea`)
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

## Nokia UI 1.1 backend subset

The inspected **Nokia UI API v1.1** Javadoc identifies Nokia and a generation
date of 6 April 2004. The selected interoperability behavior is described in `DirectGraphics`
(`setARGBColor`, `getAlphaComponent`, `drawImage`, integer `drawPixels` and
`getPixels`, plus the class-level manipulation and alpha notes).
Its [API text is mirrored here](https://nikita36078.github.io/J2ME_Docs/docs/Nokia_UI_API_1_1/com/nokia/mid/ui/DirectGraphics.html).
The [overview](https://nikita36078.github.io/J2ME_Docs/docs/Nokia_UI_API_1_1/overview-summary.html)
identifies version 1.1 and a Nokia 2002–2004 all-rights-reserved notice.
This copy has not been authenticated against an official release and contains
no implementation/distribution grant; its presence and the mirror do not
establish permission. No documentation, SDK
classes or Nokia artwork is bundled. This remains a local original experiment
under the existing publication gate, not a claim that those rights are settled.

`GraphicsState::set_argb_color` changes the same state used by LCDUI filling.
`alpha()` returns that alpha byte, while `color()` returns RGB alone. Filling
supports alpha blending with the existing integer channel rounding. All three
LCDUI color setter forms restore alpha to 255. Image/pixel drawing uses the
source's alpha independently of the current drawing color.

`graphics::nokia::Manipulation` validates fixed rotations 0/90/180/270 and the
two flip flags. Nokia counter-clockwise rotation is followed by vertical then
horizontal flipping, normalized to the existing MIDP transform. Image anchoring
uses the transformed dimensions. `draw_nokia_pixels` supports formats 888
(RGB) and 8888 (ARGB), signed source strides and clipping/translation.
RGB always draws opaque; ARGB uses alpha only when transparency is enabled.
It stages a bounded temporary source image before drawing, so bad source
layouts, dimensions and allocation failure preserve the destination.

`read_nokia_pixels` applies translation and ignores clip, unlike image readback
which has no translation. Its array indexing follows the Nokia formula without
MIDP Image.getRGB's additional nonoverlap-stride restriction. Overlapping
output rows are written in row order; that tie-breaking order is project
policy. Regions must have nonnegative arguments and fit the translated target.
Array bounds are validated before writes. RGB output has a zero high byte;
ARGB output retains the target's alpha; ordinary display targets remain opaque.

Byte/short formats, polygons, triangles, FullCanvas,
DeviceControl and sound remain unsupported. There are no guest Nokia classes,
device-version properties, or saved drawing-state records. Supporting two
integer formats is not support for the whole Nokia UI API.

## Owned images and transparent drawing targets

`graphics::image::RasterImage` owns one bounded Surface and its mutability rule.
`new_mutable` creates an opaque white image; `from_rgb` copies the required
source prefix into an immutable image, retaining alpha only when requested.
`immutable_copy` creates independent immutable pixels. Immutable images reject
`bind_graphics` before changing the image or supplied drawing state. The
public surface view is read-only, so it cannot bypass that restriction.
These operations exercise the MIDP 2.0 Image contracts already referenced
above. Constructors use Rust unsigned dimensions; guest signed dimension
checks and exception admission remain a binding responsibility.

`new_nokia_argb` creates a mutable image initialized with exact ARGB words,
including transparency, from the Nokia UI 1.1
[DirectUtils.createImage(int,int,int) contract](https://nikita36078.github.io/J2ME_Docs/docs/Nokia_UI_API_1_1/com/nokia/mid/ui/DirectUtils.html).
It has the same source-authenticity and use-basis gaps as the Nokia material
above. Only a mutable image's typed borrow opens an ARGB drawing destination;
the ordinary raw `Graphics::bind` keeps its opaque-target check.

Compositing stores straight ARGB. For source alpha `s` and destination alpha
`d`, the unrounded output-alpha weight is `w = s*255 + d*(255-s)`.
Output alpha rounds `w/255` to nearest; each channel rounds
`(source_channel*s*255 + destination_channel*d*(255-s))/w` to nearest.
A transparent source preserves the destination word exactly; an opaque source
replaces it exactly. Integer rounding is project policy. For opaque targets
this reduces to the existing blending rule. Standard mutable images remain
opaque through supported operations. Logical image and Nokia readback retain
ARGB words without presentation filtering.

Drawing states remain separate from image ownership so several Graphics
states can address the same image sequentially. A fresh guest `getGraphics`
must create fresh state; later native calls must retain their original state.
This backend layer assigns no guest IDs and serializes neither images nor
drawing states. The execution binding below supplies those identities and
recovery for its explicitly admitted subset.
The runtime must also bound aggregate image count and pixel bytes; a per-image
pixel bound is not an aggregate guest heap policy.
Encoded image loading and PNG decoding remain unsupported. The bounded guest
binding below now owns image identities and versioned graphics recovery;
backend-only callers still own their own target association and persistence.

## Solid line and rectangle strokes

`draw_line` includes both endpoints with a one-pixel solid stroke. MIDP 2.0
Graphics leaves the exact diagonal samples unspecified, but requires clipping
to preserve the samples of the original line. This backend canonicalizes the
major axis in increasing order, then selects the nearest minor-axis pixel
for each major-axis step. Half-way offsets round toward the minor endpoint.
That tie rule and reversal-invariant sampling are project raster policy.
The zero-length line draws one pixel.

Only major-axis positions inside the clip are evaluated, using offsets from
the original endpoints. Clipping does not restart the rounding phase.
Widened coordinate arithmetic and u128 products handle signed-int endpoint
extremes. Work per line is bounded by the clip width or height, with no
allocation or iteration over the original possibly billion-pixel span.

`draw_rect` outlines width+1 by height+1 pixels. Negative extents draw nothing;
a zero extent collapses to a line or one pixel. Endpoint arithmetic is widened
before addition. Corners are composited once per rectangle call, which is this
backend's policy for Nokia ARGB colors. Drawing applies the same translation,
clip and source-over rule on opaque or mutable ARGB image targets.
Only solid strokes are supported; stroke-style selection and DOTTED remain
unimplemented. These methods do not alter logical size, presentation, clock,
or host pause/speed controls.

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
without changing the interpreter. The execution binding owns the image-target
identities and retained state listed below. Screen identities, the Canvas paint
lifetime and broader method admission remain open. Equal dimensions do not
establish target identity; the embedding must bind each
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

The session checkpoint captures its raw surface and, through the execution
heap, the admitted Image/Graphics records below. It does not capture
presentation settings or unimplemented screen/3D state. Future guest targets
must extend the owning codec with versioned bounded records, validate them
before mutation, and prove continuation in a different process. Restore/resize
must invalidate host render caches and recreate them from retained logical
state; native texture IDs and pending unowned work cannot enter that codec.
Host pause/speed settings remain governed by the existing session contract.

## Reproduction and limits

`cargo test --locked --test graphics_tests --test image_drawing_tests --test presentation_tests --test nokia_graphics_tests --test raster_image_tests --test line_drawing_tests` exercises
pixels, clip/translation, alpha, signed layouts, atomic rejection, distinct
render/output sizes, input mapping and transformed image composition. These
are original Rust tests, with no guest JAR or third-party sample. The following
writes an original 96x64 CPU raster at 384x256 output and checks logical
readback/input mapping. That output is upscaled, not higher-resolution
rasterization. Neither command is evidence that a MIDlet or commercial game ran.

```sh
cargo run --locked --example graphics_probe -- output.ppm
cargo run --locked --example nokia_graphics_probe -- nokia-output.ppm
```

Fonts, DOTTED strokes, arcs, PNG decoding, Canvas/display lifecycle,
guest event dispatch, M3G, Mascot Capsule, shaders and their additional state
remain outside this increment.

## Bounded guest Image/Graphics binding

The closed-bundle paths admit exact standard calls to Image.createImage(II),
createRGBImage([IIIZ), getGraphics, getRGB([IIIIIII), getWidth, getHeight and
isMutable. Graphics admits fillRect(IIII), setColor(I), translate(II) and
setClip(IIII). Return descriptors are the standard Image/Graphics references,
int, boolean or void. Other overloads, constructors and guest subclassing of
these platform classes are explicitly unsupported. Application definitions
cannot shadow the bootstrap identities. These are offscreen image targets;
no Canvas or display Graphics is created.

The host can pass an owned Graphics reference to an exact prepared guest
callback, including an inherited protected implementation. The
[typed callback contract](wp05-concurrency-contract.md#host-callback-activation)
defines argument validation and recovery. This passes the existing image
Graphics identity with retained state; Canvas/display dispatch and screen
Graphics lifetime remain open.

Each Image ObjectId owns one RasterImage. RGB factories copy from the real
int[] heap body, retaining ARGB bits when requested; later array writes cannot
change the image. Mutable images start opaque white. Each successful
getGraphics creates a new Graphics ObjectId with its own black color, zero
origin and full-image clip, targeting the same mutable Image ID. Font/stroke
selection is not bound; the admitted non-text operations use the default
solid behavior. Immutable getGraphics throws IllegalStateException. Setter
state persists across native calls and snapshot restore.

Native readback writes directly into the VM int[] after the backend validates
the complete region/layout. It shares the u32 backend's signed-stride,
empty-region and all-or-nothing bounds behavior. Null receivers/array inputs
throw NullPointerException; invalid dimensions or readback region/stride throw
IllegalArgumentException; short factory data and invalid output indexes throw
ArrayIndexOutOfBoundsException. Cases with several invalid arguments retain
the binding's stated receiver/input, then backend validation order rather
than claiming an additional MIDP ordering guarantee. Boolean native input is
restricted to canonical 0/1; other bytecode-supplied values are explicitly
unsupported by this subset.

All records share the existing 64-object heap bound. Images have the existing
1,048,576-pixel per-target bound and a combined 4 MiB pixel budget, separate
from the 4 MiB primitive-array payload budget. ImageLimitExceeded,
AllocationFailed and the backend translation resource bound are host
failures, not invented guest argument exceptions or OutOfMemoryError.
Preflight failures preserve the failed instruction and existing data.

The [wire-9 contract](wp04-host-feasibility-contract.md#lcdui-image-heap-codec)
saves exact logical pixels, mutability, target IDs and retained drawing state.
It checks opaque mutable pixels, live mutable target identity, dimensions,
clip/translation and budgets before replacing the target VM. No renderer,
GPU, shader or presentation pointer is durable. Image/Graphics aliases survive;
detached forks own independent pixel copies. Original guest tests and separate
producer/restorer processes exercise these boundaries, including a combined
array/image checkpoint exceeding 8 MiB. The API basis remains the MIDP 2.0 Image and
Graphics contracts linked above; full CLDC/MIDP clauses, distribution rights
and the existing publication gate remain unresolved.
