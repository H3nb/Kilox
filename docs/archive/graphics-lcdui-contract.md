# Local graphics backend and LCDUI integration boundary

**Status:** unpublished CPU backend and bounded LCDUI image/Canvas binding.
`graphics` and `presentation` are callable Rust code; the execution heap also
binds the Image/Graphics and Canvas/display subsets below.
This does not establish MIDP, Nokia UI, M3G or Mascot Capsule compatibility.
Runtime publication depends on the [implementation-use review](https://github.com/H3nb/Kilox/issues/43).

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
The Rust borrowing boundary excludes self-drawing. The guest binding below
distinguishes undefined drawImage self-drawing from forbidden drawRegion
source/destination identity.

`copy_image_area` applies translation to source and destination, validates the
whole source, and clips only the destination. It reuses `Surface::copy_within`
to preserve original source pixels under overlap without a second image buffer.
Nonopaque source pixels are refused with `UnsupportedAlphaCopy`: MIDP defines
an exact copy for opaque mutable images, while the applicable copy semantics
for Nokia's transparent mutable extension remain unresolved in this subset.
The operation is exclusively for mutable images; the guest binding enforces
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
define the interoperable transform values. The closed-bundle subset below
binds Layer/Sprite positioning, visibility, frame state, transforms, painting,
copy construction and Sprite-to-Sprite collision; other Sprite overloads and
TiledLayer remain unsupported.
The pages carry a 2006 notice; their linked
[API documentation terms](https://docs.oracle.com/javame/license.html)
distinguish internal evaluation from a conditional compliant-implementation
grant. The terms were inspected without submitting an acceptance form or
retrieving a gated archive. This experiment does not establish an applicable
implementation/distribution grant or settle the final MIDP-version clauses.
No third-party implementation, sample program, SDK class, or artwork is used.

## Nokia UI backend and version references

The reference scope is Nokia UI API 1.0, 1.1, 1.4 and 2.0. Track the
applicable version per operation; do not infer an API version from an SDK
directory name or advertise complete version support from a backend subset.

| API version | Current source basis and limit |
| --- | --- |
| 1.0 | The inspected 1.1 and 1.4 Javadocs mark the five short formats, short draw/getPixels and triangle operations as `Since: 1.0`. A separate 1.0 release copy has not been verified; these tags establish declared introduction, not a comparison with that release. |
| 1.1 | Nokia-branded Javadoc generated 6 April 2004, described below; current drawing baseline. |
| 1.4 | Nokia-branded Javadoc generated 23 June 2010, whose overview identifies v1.4. The five short-format definitions, short draw/getPixels and triangle contracts agree with 1.1 after accounting for Javadoc's omission of implicit public interface modifiers. Original release authenticity/use rights remain unverified. |
| 2.0 | The collection's [2.0 reference entry](https://github.com/nikita36078/J2ME_Docs/blob/master/index.md) points to [this overview](https://nikita36078.github.io/J2ME_Docs/docs/nokiaapi2/overview-summary.html). Its own title does not establish a version; its footer labels the document confidential and limits use to an existing license/NDA for Series 40 application development. No such authority is established here, so this copy supplies no implementation behavior. A permitted, version-authenticated source remains needed. |

The 2.0 SDK documentation inspected for provenance has the same restrictive
footer and is also excluded as a design source. No SDK API classes or
documentation are redistributed. These source gaps do not freeze independent
work on the already bounded drawing baseline.

The inspected **Nokia UI API v1.1** Javadoc identifies Nokia and a generation
date of 6 April 2004. The selected interoperability behavior is described in `DirectGraphics`
(`setARGBColor`, `getAlphaComponent`, `drawImage`, integer/short `drawPixels`
and `getPixels`, `drawTriangle`, `fillTriangle`, plus the class-level
manipulation and alpha notes).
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

`ShortPixelFormat` additionally admits 444 RGB, 4444 ARGB, 555 RGB,
1555 ARGB and 565 RGB. `draw_nokia_short_pixels` and
`read_nokia_short_pixels` use u16 bit patterns, including values whose Java
short representation is negative. RGB input ignores unused high bits; RGB
output clears them. The same checked layout, translation, clip, manipulation
and compositing paths serve integer and short pixels. Readback ignores clip
and validates every destination index before writing.

Precision conversion is project policy: expand an n-bit channel by rounding
`value * 255 / ((1 << n) - 1)` to nearest, and quantize by rounding
`channel * ((1 << n) - 1) / 255` to nearest. Endpoints remain exact; ARGB1555
readback maps alpha below 128 to zero and 128 or above to one. Alpha is used
only when transparency is enabled. The API does not specify this rounding.
The short-format tests check channel placement, transparency, quantization,
negative strides, transformed/clipped drawing and atomic invalid layouts.

Byte formats, polygons, FullCanvas and Nokia sound remain unsupported.

### Emulated display backlight

The closed MIDlet preparer binds `com.nokia.mid.ui.DeviceControl.setLights(int,int)`
using the [Nokia UI API 1.1 DeviceControl contract](https://nikita36078.github.io/J2ME_Docs/docs/Nokia_UI_API_1_1/com/nokia/mid/ui/DeviceControl.html).
Light ID `0` accepts brightness levels from `0` to `100`. Other IDs and
out-of-range levels throw `IllegalArgumentException` before changing the
setting. The VM retains the requested level and exposes it through
`HeadlessSession::backlight_level()` for host presentation. The Canvas raster
retains its logical pixels. The checkpoint uses the existing typed static
storage and validates the level on restore. The other DeviceControl methods
remain outside this binding.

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
Backend-only callers still own their own target association and persistence.

## Explicit host bitmap text

`graphics::text::BitmapFont::unifont` selects the immutable pinned GNU Unifont
17.0.05 data. `measure`, `measure_range` and `char_width` report literal UTF-16
advances; `Graphics::draw_text` and `draw_text_range` receive that font explicitly.
The bitmap renderer takes an explicit font for each call. VM-owned selection
and persistence are described under [guest text](#guest-font-and-graphics-text).

The API/layout basis is **MIDP 2.0**
[Font](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Font.html)
metrics and the
[Graphics text-anchor contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html).
Widths include inter-character advance; height includes the line spacing below
the glyphs. The chosen BDF explicitly provides height 16 and baseline 14. Each
glyph advances 8 or 16 pixels, matching its bitmap box. TOP, BASELINE and BOTTOM
anchors use those same metrics, together with LEFT, HCENTER or RIGHT; zero is
TOP|LEFT. VCENTER, missing axes, multiple values per axis and unknown flags are
invalid for text. ImageAnchor is deliberately separate. Centering uses integer
width/2 as in the API examples. These contracts do not prescribe handset pixels.

Project backend policy is one glyph per UTF-16 unit in logical left-to-right
order. C0/C1 controls, surrogate units and absent glyphs use U+FFFD with its
8-pixel native advance. Surrogate pairs become two fallback glyphs. Mapped
units use their pinned glyph even where language layout would require
combining or shaping. The source and original notices are retained in the
[font assets](../assets/fonts/unifont-17.0.05/README.md).

Measurement and drawing accept at most 1,048,576 selected units. Ranges allow
nonnegative length and an empty range at the end. Invalid range/anchor/limit
errors occur before drawing, including when the clip is empty or color alpha
is zero. Positions, translations and anchor offsets are combined in i64 before
clipping. Drawing traverses immutable row masks directly, allocates no runtime
text buffer, preserves drawing state and only visits clipped glyph pixels.
It uses the same straight-ARGB source-over operation as the other CPU primitives;
ordinary LCDUI colors remain opaque, while the existing Nokia ARGB backend
color extension retains its existing alpha policy. That extension is not a
new standard MIDP alpha requirement for text.

Original backend tests exercise real Latin/CJK/Hangul masks, metrics, fallback,
range/anchor atomicity, widened coordinates, clipped translation and compositing.
`cargo run --locked --example text_probe -- output.png` writes a native Surface
QA image with ASCII/CJK/Hangul, aligned TOP/BASELINE/BOTTOM text and clipping.
It uses the bundled glyphs and existing PNG encoder.

## Guest Font and Graphics text

Closed bundles bind the public Font factories, attributes and metrics, plus
`Graphics.getFont`, `setFont`, `drawChar`, `drawChars`, `drawString` and
`drawSubstring`. Image contexts and Canvas paint leases use the same
renderer. Each context begins with the system, plain, medium font.
`setFont(null)` returns the context to that selection. Both high-level text
roles use the same default.

Kilox rasterizes small, medium and large at 12, 16 and 24 pixels from the
pinned bitmap. System and proportional faces use variable glyph advances.
Monospace uses uniform cells. Bold thickens a mask by one pixel, italic
slants its rows, and underline marks the baseline. Width measurement and
drawing use the same advances, including style spacing. Kerning, shaping and
bidirectional layout remain open.

Each Font is an immutable guest object. Factory calls reuse the same live
identity for matching attributes. A Graphics object retains its explicit
selection through collection and restore. Checkpoints validate the Font
attributes and reference type before committing the heap. Older programs
retain their previous Graphics record layout. Font usage selects standalone
runtime profile 33 and scheduler profile 46.

The original package fixture verifies invalid ranges and anchors, clipped
image text, collection, and restoring a Canvas paint from a fresh process.
Continuation matches the uninterrupted pixels and final checkpoint.

## PNG image backend

`RasterImage::from_png` decodes an immutable image without VM heap identities
or guest-native admission. Its format basis is the **MIDP 2.0 Image PNG**
[requirements](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html)
and **PNG 1.0**, published as [RFC 2083](https://www.rfc-editor.org/rfc/rfc2083.html),
especially §§2.3–2.6, 3, 4.1, 4.2.9, 5, 6 and 7. These cover legal
color/depth combinations, interlace, transparency, chunk structure, zlib and
filtering. The existing MIDP implementation-use/publication gate remains open;
PNG specification text and third-party images are not bundled.

The reviewed `png` codec expands all 15 legal color-type/bit-depth combinations,
palettes and tRNS, the five row filters, DEFLATE and None/Adam7 interlace.
Transparency matching occurs at original sample precision before conversion.
The backend retains straight ARGB: 16-bit RGB/gray channels round
`value * 255 / 65535` to nearest. Source alpha zero and maximum remain exact;
intermediate 16-bit alpha rounds and clamps to 1..254 so it remains intermediate.
Resampling is project policy; no gamma/color-management accuracy is claimed.

A bounded envelope pass retains IHDR, PLTE, IDAT, IEND and tRNS, discarding
other ancillary chunks before the codec can expand metadata or interpret
animation controls. It preserves original chunk-order checks, including
consecutive IDATs, IHDR first and terminal IEND, and rejects unknown critical
chunks or truncated/overflowing chunk ranges. Retained chunk CRCs and the zlib
Adler checksum are checked. Ignored ancillary payloads and their CRCs are not
validated. APNG controls do not change decoding of the default IDAT image.

Project resource policy limits encoded input to 4 MiB, dimensions to positive
signed-32-bit values and at most 1,048,576 pixels, expanded raw output to 8 MiB,
and final ARGB to 4 MiB. Wrapper buffers use fallible reservation; filtered
encoding adds at most one input-sized staging buffer. The codec workspace
limit is 32 MiB and is documented upstream as best effort. Internal library
allocations are not universally fallible, so these are not a hard process-RSS
ceiling or universal OOM recovery guarantee. `png_dimensions` checks only the
signature/IHDR/CRC and image bounds for caller preflight; it does not validate
the remaining image. Errors distinguish malformed data, resource limits,
wrapper allocation failure and unexpected decoder/API invariants.

Original generated fixtures cover sample formats, original-depth tRNS
collisions, alpha endpoints/intermediates, filters/Adam7, split IDAT,
stored/fixed/dynamic DEFLATE, ignored metadata, corruption and bounds. They
also verify the maximum-pixel RGBA16 row, immutable readback and compositing;
see the [fixture recipe](../tests/fixtures/README.md#original-png-images).
The guest byte-array, input-stream and named-resource factories below apply
the existing image identity and aggregate-budget rules to these pixels. No
encoded bytes or codec state are serialized as part of an Image; a separately
reachable guest byte array retains its ordinary array state.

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
MIDP `Graphics.setStrokeStyle` accepts `SOLID` (the default) and `DOTTED`;
other values raise `IllegalArgumentException` before changing state. The
stroke belongs to one Graphics object, and `getStrokeStyle` reports it.
Lines, rectangle outlines, rounded outlines, and arcs in dotted mode keep
alternating samples along each stroke's raster axis. The phase depends on shape
geometry and is preserved when clipping. Fill, image, and text operations
ignore stroke style. Rounded outlines use the boundary of the inclusive
rounded rectangle with the same diameter normalization as rounded fills.
[MIDP 2.0 Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)

## Triangle drawing

The Rust backend `fill_triangle` uses the current color and includes the
three connecting lines, following MIDP 2.0
[Graphics.fillTriangle](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html#fillTriangle(int,%20int,%20int,%20int,%20int,%20int)).
`draw_nokia_triangle` and `fill_nokia_triangle` use their explicit ARGB color
without changing drawing state; the Nokia 1.1/1.4 DirectGraphics triangle
contracts above are their API basis. LCDUI fillTriangle is bound below;
the Nokia triangle methods remain backend-only and imply no complete Nokia
version support.

The raster policy combines integer pixel positions in the closed geometric
interior with the samples of all three original solid lines. Outlines use
only those line samples. Each covered pixel is composited once per triangle,
including shared vertices, overlapping edges and zero-area triangles. A
zero-area triangle reduces to its connecting lines; coincident vertices can
reduce it to one pixel. Reordering vertices leaves coverage unchanged.

Translation and clipping apply without changing the original samples. Cross
products use i128; line sampling retains its existing widened arithmetic.
There is no allocation or floating-point conversion. Work is bounded by the
intersection of the vertex bounding box and the clip, at most the target's
1,048,576 pixels, rather than guest coordinate span. The triangle tests cover
known pixels, line inclusion, vertex order, clipped translation, signed-int
coordinate extremes, degenerate shapes, ARGB compositing and state retention.

## LCDUI arcs

`Graphics.fillArc(x, y, width, height, startAngle, arcAngle)` fills the
elliptical sector in the current color. Zero degrees points right. A
positive sweep runs counter-clockwise and a negative sweep runs clockwise.
Angles use ellipse coordinates, so the 45-degree ray points toward the
upper-right corner of the bounding rectangle even when it is non-square.
Nonpositive dimensions and zero sweeps draw nothing. Sweeps of magnitude
360 degrees or more fill the ellipse.
[MIDP 2.0 Graphics.fillArc](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)

Kilox tests pixel centers against the ellipse and its sector boundaries.
Integer coverage and fixed direction coefficients are shared across hosts.
Translation and clipping use the existing Graphics state, and the fill visits
only the arc bounds intersected with the clip.

`Graphics.drawArc(x, y, width, height, startAngle, arcAngle)` uses the same
angle conventions. The solid outline uses inclusive bounds of
`width + 1` by `height + 1` pixels. Negative dimensions and zero sweeps draw
nothing. A zero dimension projects the selected sweep onto the remaining
axis. The raster selects crossings by angle before rounding them to pixels.
It rounds both endpoints and blends each selected pixel once. Sampling work scales
with the clipped width and height, even at signed-int extremes.
[MIDP 2.0 Graphics.drawArc](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html#drawArc(int,%20int,%20int,%20int,%20int,%20int))

The original guest fixture restores the first fill, clip, translation and
color in a fresh process, then fills and outlines clockwise sectors.
[Arc tests](../tests/arc_drawing_tests.rs)

## LCDUI rounded rectangle fill

`Graphics.fillRoundRect(x, y, width, height, arcWidth, arcHeight)` fills
with the current color. MIDP 2.0 specifies that nonpositive `width` or
`height` draws nothing, and defines the two arc dimensions as the horizontal
and vertical diameters at the four corners. Translation and clipping follow
the shared `Graphics` state contract above. The [MIDP 2.0 Graphics API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
does not specify behavior for nonpositive or oversized arc diameters; this
backend clamps each to its corresponding rectangle extent, and treats a
normalized zero diameter on either axis as square corners.

Coverage samples pixel centers against the corner ellipse. Each clipped row
uses an integer ellipse test and binary search for its first covered pixel;
the opposite edge is mirrored to form one contiguous fill span. Work visits
only rows in the translated bounds intersected with the clip and pixels in
that row's visible span. Each covered pixel is composited once, including
with translucent Nokia drawing colors. The implementation uses widened
integer arithmetic and no floating-point geometry.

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
identities and retained state listed below. Canvas screen identities and paint
leases use the bounded controller below; broader method admission remains open. Equal dimensions do not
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

The session checkpoint captures its private probe raster for legacy sessions.
Canvas sessions instead retain one canonical screen in the execution core,
alongside Image/Graphics records and UI controller state. Presentation settings
and unimplemented 3D state are excluded. Future guest targets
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

The Canvas controller below describes `Canvas.serviceRepaints()`.

## Bounded guest Image/Graphics binding

The closed-bundle paths admit exact standard calls to Image.createImage(II),
createImage(String), createImage(Image,IIIII), createImage([BII),
createImage(InputStream), createRGBImage([IIIZ), getGraphics,
getRGB([IIIIIII), getWidth, getHeight and isMutable. Graphics admits
fillRect(IIII), fillRoundRect(IIIIII), drawRoundRect(IIIIII), drawLine(IIII),
drawRect(IIII), fillTriangle(IIIIII), fillArc(IIIIII), drawArc(IIIIII),
setColor(I), setColor(III), setGrayScale(I), setStrokeStyle(I), getStrokeStyle(),
translate(II), setClip(IIII), clipRect(IIII), getColor,
getRedComponent/getGreenComponent/getBlueComponent, getTranslateX/Y and
getClipX/Y/Width/Height, drawImage, drawRegion, copyArea and drawRGB.
Return descriptors are the standard Image/Graphics references,
int, boolean or void. Other overloads, constructors and guest subclassing of
these platform classes are explicitly unsupported. Application definitions
cannot shadow the bootstrap identities. Image methods address owned offscreen
images; Graphics methods also address the paint-scoped screen targets below.

### Sprite copy construction

`Sprite(Sprite)` copies the source sprite's position, visibility, reference
pixel, frame dimensions, sequence and current frame, collision rectangle and
transform into the new object. A mutable source image is captured as immutable
pixels. The internal frame-sequence array is read-only and can be shared until one
sprite replaces its sequence. A null source raises NullPointerException.
The original Sprite fixture verifies the copied attributes across
fresh-process recovery and compares pixels after mutating the source
image. [MIDP 2.0 Sprite](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html)

### Sprite-to-Sprite collision

`defineCollisionRectangle` stores a rectangle relative to the untransformed
frame; construction initializes it to the frame bounds, zero extents are
accepted, and negative width or height throws `IllegalArgumentException`.
`collidesWith(Sprite, boolean)` returns false when either Sprite is invisible
or the transformed collision rectangles do not intersect. With `pixelLevel`
false, intersecting bounds are sufficient. With `pixelLevel` true, it checks
only the overlap of those rectangles and the current transformed frame pixels;
pixels outside either frame are transparent, and both source pixels must be
fully opaque. It reads the selected raw frame's current image pixels, so a
mutable image's current contents are observed. A null Sprite throws
`NullPointerException`. These behaviors follow the MIDP 2.0
[Sprite collision and rectangle contracts](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html)
and [Image alpha contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html).

The four collision rectangle integers are ordinary hidden Sprite instance
fields. Existing generic checkpoint encoding persists them; heap checkpoints
use runtime version 36 and scheduler checkpoints use Sprite-specific runtime
versions 58 and 61–66 so old Sprite layouts are rejected. Scheduler versions
59 and 60 remain reserved for other runtime changes. Programs without Sprite
keep their existing checkpoint profile and the wire format is unchanged. The
original `SpriteCollisionProof` fixture covers bounds and opaque-pixel checks,
all eight transforms, current frame selection, visibility, custom and empty
rectangles, collision-rectangle copy behavior, out-of-frame transparency,
semitransparent versus opaque pixels, the declared exceptions and fresh-process
checkpoint recovery. This is focused guest evidence, not a Java ME conformance
claim.

### Cropped and transformed image factory

`Image.createImage(Image, x, y, width, height, transform)` returns an immutable
image containing the selected source pixels after one of the eight MIDP 2.0
Sprite transforms. Width and height must be positive, and the region must fit
the source. A null source throws NullPointerException. Invalid bounds,
dimensions or transform throw IllegalArgumentException. Quarter turns swap the
output dimensions. The factory snapshots mutable sources and preserves ARGB
words, including transparency, from immutable sources. Kilox creates a distinct
image for every successful call, including when the crop and transform select
an entire immutable image unchanged.

At the existing allocation safepoint, the binding validates the live source,
region and transform and estimates output pixel bytes. The source remains a
guest root while unreachable images may be collected; the same call is then
retried. The native call revalidates, checks the per-image and aggregate
image-pixel budgets, reserves an object identity, copies transformed pixels
into a new Surface and commits only the immutable Image record. Existing image
records already retain exact pixels and mutability in checkpoints, so no
checkpoint layout changes are needed. A single image is capped at 4 MiB.
The Large MIDlet heap profile permits 8 MiB of aggregate decoded pixels.
Other profiles retain the 4 MiB aggregate bound. The focused fixture covers all
transforms, alpha-preserving crops, mutable-source snapshots and exception cases.
A fresh process resumes a pending factory call after collection and verifies
the mirrored ARGB output.
[MIDP 2.0 Image.createImage(Image, int, int, int, int, int)](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html#createImage(javax.microedition.lcdui.Image,%20int,%20int,%20int,%20int,%20int))
and [Sprite transform constants](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html)
are the public API basis.

### Encoded byte-array factory

`Image.createImage(byte[], offset, length)` decodes only the selected byte range
into a new immutable Image. PNG is the only admitted encoded format. Null input
throws NullPointerException; invalid ranges throw ArrayIndexOutOfBoundsException;
unsupported/malformed image data throws IllegalArgumentException. Range policy
requires nonnegative offset, positive length and a checked end no greater than
the array length. Whole-array images and subranges ending exactly at the last
byte are accepted. This follows the explicit inclusive-end formula in the
[MIDP 1.0 Image API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp1.0/jsr037/javax/microedition/lcdui/Image.html)
and the no-overrun prose shared with the
[MIDP 2.0 API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html).
The latter's strict-less-than formula conflicts with that prose; selecting
inclusive end is explicit local policy, not a claim of a confirmed erratum.
The MIDP 2.0 return/exception and PNG/alpha contracts remain the behavior basis.

For multiply-invalid inputs this binding checks null/type, range, header bounds,
aggregate pixel budget and available object identity before full decoding.
It does not assert that MIDP mandates that entire error order. The existing
1,048,576-element byte-array limit bounds the selected guest encoding to 1 MiB,
even though the standalone backend permits 4 MiB. The array budget and the
separate 4 MiB image-pixel budget are unchanged. Resource limits report the
existing host ImageLimitExceeded, fallible allocation reports AllocationFailed,
and an unexpected decoder invariant reports UnsupportedClassOperation; these
are not fabricated guest argument exceptions or OutOfMemoryError.

At the existing instruction safepoint, shared checked range validation and a
33-byte stack copy of IHDR estimate pixel pressure without decoding or allocating
an image. All guest operands remain GC roots. Collection may reclaim unreachable
image payloads before retrying the same instruction; heap indexes are resolved
again from stable IDs. The native call revalidates, reserves the object slot,
copies signed byte patterns into a bounded fallible byte buffer, decodes, then
commits a new Image identity only on success. It never changes the byte array or
retains it as an Image dependency. A failed factory may still trigger ordinary
collection or create a guest Throwable through the existing fault path.

The native call is synchronous and has no saved decoder continuation. Existing
Image pixels/mutability and ordinary array records suffice for checkpointing;
no object body, wire version, or guest descriptor family is added. Original
fixtures exercise pre/post-factory and native-fault restoration in separate
processes, plus pressure collection with a live byte source, unchanged failed
instructions, immutable readback and drawing.

### Named resource factory

`Image.createImage(String)` resolves a bounded resource from the active suite
archive and decodes it into a new immutable Image. This subset supports PNG.
Null names throw `NullPointerException`; missing, unreadable, or malformed
resources throw `IOException`. Absolute names begin at the JAR root. Relative
names use the package of the guest class containing the call, then share
`Class.getResourceAsStream` canonicalization: dot segments collapse, parent
segments cannot escape the JAR, and class files are not exposed as resources.
The MIDP 2.0 API refers to `Class.getResourceAsStream` resource rules but does
not name the class anchor for this static factory; using the invoking guest
class is project policy.

The allocation safepoint reads the bounded resource to inspect its PNG IHDR
and estimate pixel pressure while the name remains a guest root. It can
collect unreachable image payloads before retrying the call. The native call
re-reads and validates the resource, checks the aggregate image budget,
decodes it and commits the existing Image record. The operation adds no
checkpoint state or wire-format fields; restored images retain their decoded
pixels through the existing heap image record. The original guest fixture
checks relative/absolute resource names, pixels and immutability, missing and
malformed resources, a null name and a checkpoint round trip.

[MIDP 2.0 Image.createImage(String)](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html#createImage(java.lang.String))
and the [Application Resource Files rules](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html)
are the behavior basis. Resource size and pixel limits remain project policy.

### InputStream factory

`Image.createImage(InputStream)` dispatches the stream's virtual bulk
`read(byte[], int, int)` from prepared VM frames. A zero bulk result triggers
one single-byte read. Short reads advance by the reported byte count. The
reader consumes a PNG through the CRC of its `IEND` chunk and leaves the
stream open. A null stream throws `NullPointerException`. InputStream I/O
exceptions propagate with their identity. Truncation, invalid byte counts
and malformed PNG data throw `IOException`. The decoder produces an
immutable Image under the same pixel and decoder resource budgets as the
byte-array factory.
[MIDP Image API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html)
[PNG 1.0 chunk framing](https://www.rfc-editor.org/rfc/rfc2083.html#section-3)

The read frames retain the stream, byte count and lazily allocated 16 KiB
heap buffers. The ordinary array budget bounds aggregate guest payload and
the PNG backend caps encoded data at 4 MiB. The checkpoint validator checks
the active frame's buffer references and requires buffers for all bytes its
cursor has consumed. The decoder uses a transient Rust buffer after reading
completes. An original MIDP fixture
restores while a guest read is sleeping across a PNG chunk header boundary,
then checks pixels, the following stream byte and the resulting checkpoint
in a fresh process. [Stream image tests](../tests/image_stream_tests.rs)

Encoded factories currently support PNG. Baseline JPEG is an additional
MIDP 2.1 requirement.
[JSR 118 MIDP 2.1 maintenance change 38](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)

### Graphics state and drawing

The host can pass a timeline-scoped Graphics handle to an exact prepared guest
callback, including an inherited protected implementation. The
[typed callback contract](wp05-concurrency-contract.md#host-callback-activation)
defines argument validation and recovery. This passes the existing image
Graphics identity with retained state. It does not create a screen paint lease
or authorize another context to draw through a retained screen Graphics.

State getters and setters validate the same target and active paint lease
before accessing state. RGB component/gray values outside 0..255 throw the
existing IllegalArgumentException without mutation; a null receiver throws
NullPointerException first. Packed-color readback excludes the high byte.
Clip getters use the current translated coordinate system; passing their
rectangle to setClip without translating again preserves the physical clip.
clipRect intersects the existing clip and cannot enlarge it. These methods
reuse retained GraphicsState fields and do not change heap allocation or any
checkpoint layout. getGrayScale remains unsupported: no RGB-to-gray policy
has been admitted by this increment. Stroke/font and other drawing
bindings remain separate work.

The MIDP 2.0 Graphics member contracts linked above are the behavior basis.
Original `graphics_state_guest_tests` exercise colors, failure atomicity,
independent image Graphics, translated clipping, suspended paint restore,
expired-lease getter/setter rejection and continuation in a separate process.

Line, rectangle and triangle natives use the same validated target path as
fillRect. Image drawing binds the mutable image to its retained GraphicsState;
screen drawing validates the executing paint lease before binding the
canonical logical screen. Arguments retain their complete signed-int range.
The solid line sampling and triangle raster rules above remain project
policies, not historical device pixel claims. drawRect covers width+1 by
height+1; negative extents draw nothing and zero extents collapse to a line
or point. The target/lease check precedes even no-op geometry. Drawing does
not change color, translation or clip and introduces no heap/codec records.
`graphics_drawing_guest_tests` exercise exact image/screen pixels, reversed
clipped lines, degenerate rectangles/triangles, signed-int extremes, null
receivers, active-paint recovery, expired leases and separate-process restore.

drawImage and drawRegion borrow the original source image and the selected
target without cloning a raster. Region transforms and anchors use the
validated backend values above, with widened coordinate arithmetic. Drawing
from the same logical image is rejected before acquiring the borrows:
drawRegion throws IllegalArgumentException, while drawImage reports
UnsupportedClassOperation for the API's undefined self-draw case. Null sources
throw NullPointerException; invalid anchors/transforms/source regions throw
IllegalArgumentException. Receiver and paint-lease validation comes first,
then source identity, alias checks and backend argument validation. This
ordering for multiply invalid arguments is an explicit binding policy.

drawRGB reads the VM int[] in place through an i32 adapter to the same checked
layout/compositing path used by the u32 backend. Signed/overlapping scanlines
and source alpha retain their backend behavior. A nonpositive width or height
does not access array elements; the source must still be nonnull and the
boolean must satisfy the existing canonical 0/1 input restriction. For a
nonempty region, all source indexes are validated before any drawing, even
with an empty clip. Bad indexes throw ArrayIndexOutOfBoundsException.

copyArea is admitted only on mutable image targets, preserving original source
pixels under overlap and applying translation to both areas. After receiver/
lease validation, a screen target throws IllegalStateException before
geometry validation, including for an empty copy. Invalid source bounds or
anchor throw IllegalArgumentException. The backend's UnsupportedAlphaCopy
remains an explicit UnsupportedClassOperation host failure; there is no
successful fallback for nonopaque source copying. Guest mutable images are
currently opaque; Nokia transparent mutable-image admission remains separate.

These operations do not allocate VM objects or change retained drawing state,
object identities or checkpoint layouts. `graphics_blit_guest_tests` execute
alpha composition, all eight transform values, negative stride, overlapping
source rows/copies, atomic failures, screen-copy prohibition, expired leases
and separate-process recovery with identical final pixels/session bytes.

Each Image ObjectId owns one RasterImage. RGB factories copy from the real
int[] heap body, retaining ARGB bits when requested; later array writes cannot
change the image. Mutable images start opaque white. Each successful
getGraphics creates a new Graphics ObjectId with its own black color, zero
origin and full-image clip, targeting the same mutable Image ID. Text uses
the [guest Font selection](#guest-font-and-graphics-text). The admitted
non-text operations use solid strokes. Immutable getGraphics throws IllegalStateException. Setter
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

## Bounded Canvas/display controller

The MIDlet bundle admits Display.getDisplay(MIDlet), getCurrent and
setCurrent(Displayable); Displayable.getWidth/getHeight/isShown; Canvas
construction and both repaint overloads. User Canvas objects retain ordinary
instance fields. Their public/protected constructors use the existing typed
argument and delegation subset, reaching VM-owned Canvas/Displayable
no-argument superconstructors. Direct user
subclasses of Display/Displayable and guest Display constructors are rejected.
The optional Image/Graphics binding above composes with these screen targets.

One completed Display object retains the selected MIDlet identity;
getDisplay(null) throws NullPointerException at the guest invocation PC.
Repeated calls return the same object. getCurrent reports the committed
selection, independently of visibility. setCurrent replaces a pending request;
it does not queue every intermediate screen. A null request keeps current
and requests background. Selection can occur in the MIDlet constructor;
dimensions are available after Canvas.super() even before the user constructor
returns. UI callbacks wait for both MIDlet and Canvas construction to finish.
The existing completed-object checkpoint restriction still applies.

Geometry is a fixed logical drawable area. Titles, tickers, command
presentation and system-screen occlusion do not affect its dimensions. The
initial host-supplied RGB raster becomes opaque
when adopted as the canonical screen. HeadlessSession.surface() borrows it
read-only. surface_mut() returns Some only for legacy private probe rasters
and None for UI sessions; hosts cannot replace UI geometry or write arbitrary
alpha through that API. The private setPixel probe is unavailable for UI
screens. Native guest drawing owns screen mutations.

Under the default AMS policy, construction and initial Paused state remain
background. MidletRuntime.request_start marks the UI as started before the
start hook. This latch survives checkpoint restore; subsequent lifecycle
pause/resume does not itself change foreground. The host can explicitly call
set_foreground on the lifecycle controller or raw headless session. A host
denial remains binding until a host grant, across application requests and
restore. Host grants override application background interest. The target's
explicit host setting is retained during restore, like pause/rate controls;
it is not an OS-window identity in the image. Raw MIDlet sessions require an
explicit grant, including after restoring a started lifecycle image. The
saved startup latch alone cannot grant foreground to a raw target.
Foreground changes take effect at a UI callback boundary,
including when requested during emulator pause.

Every concrete Canvas has its exact sizeChanged(II), showNotify(),
paint(Graphics), keyPressed(I), keyReleased(I) and hideNotify() implementations
prepared automatically, including inherited protected methods unreachable by
ordinary bytecode calls. Native methods and normative empty defaults are
enqueued lazily through class-environment resolution. User overrides keep
normal virtual selection; paint requires a concrete guest implementation.
General host callback APIs cannot directly activate these Canvas events.

One UI event activation remains active across virtual timer or pure host
request suspension. Size is delivered before first show; shown becomes true
after showNotify returns and false before hideNotify starts. Each show
invalidates the whole screen. Dirty rectangles coalesce; requests made during
paint remain pending for the next paint. Nonpositive/offscreen or hidden
repaint requests do nothing. Key input uses the existing logical timeline;
due input is discarded in background and retained during emulator pause.
When both input and dirty paint remain pending, the controller alternates
after completed input/paint activations. This host scheduling policy prevents
continuous repainting or queued input from starving the other. A key can
precede a first repaint after show; MIDP does not promise paint-first ordering.

Every paint receives a new Graphics identity with black opaque color, zero
translation, the dirty clip and fixed solid/default non-text drawing state.
setClip may enlarge that initial clip within target bounds; dirty is not a
permanent clipping ceiling. Every screen Graphics operation checks its target,
paint lease and currently executing scheduler context before mutation. The
lease remains valid while that paint is suspended, and cannot be used after
its context terminates or by a different context. A retained expired Graphics
causes UnsupportedClassOperation at the failed instruction; MIDP defines
after-return use as undefined, rather than requiring an invented Java exception.
Later paints never renew its identity. Allocation pressure can reclaim
unreachable Graphics records while preserving retained expired aliases;
512 repaint cycles exercise this behavior. The heap remains bounded at 64
live records and fails explicitly when they are all reachable. See the
[collection contract](wp02-execution-contract.md#explicit-heap-identities).

`Canvas.serviceRepaints()` is admitted for the local screen controller. A
hidden Canvas or one without a pending dirty region returns immediately. For
a visible dirty Canvas, the caller waits until the controller starts a paint
for the coalesced region and that paint returns. If the call comes from an
event callback, the controller runs that paint reentrantly while retaining
the parent callback and its Graphics lease; other event callbacks do not
interleave. A call from `paint` can therefore service repaint work requested
before the nested call. Repaint requests made after a servicing paint starts
remain dirty for a later paint unless that paint makes its own nested
`serviceRepaints()` call. This bounded request snapshot avoids recursively
draining repaint work generated by a paint callback.

Waiters, nested parent activations and paint leases are checkpointed and
validated as scheduler state, rooted for collection, and exercised by a
fresh-process restore while two service paints are nested. This is a local
execution experiment, not a complete MIDP implementation or public support
claim. Later sections describe the other implemented screen types and input
mappings. Host display resizing and general device AMS behavior remain outside
this slice.

The behavior basis is MIDP 2.0 [Display](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Display.html),
[Displayable](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html),
[Canvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)
and [Graphics clipping](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html).
AMS startup/grant handling, fairness, resource bounds and undefined-use failure
are explicit project policies. The API documentation's terms and issue #30
remain separate from this bounded implementation evidence.

`cargo test --offline --locked --test canvas_runtime_tests` executes the
original scene, inherited/default callbacks, queued keys, self-repainting
fairness, foreground/startup authority, pause at 200% speed, expired Graphics,
host-request suspension, combined reference-check/UI restore and hostile
image rejection. Producer/restorer child
processes continue timer, clipped repaint and foreground-show images and
compare exact final lifecycle/session bytes and pixels. This is a bounded
headless proof, not device, commercial-game, full MIDP or Nokia UI qualification.

`cargo test --offline --locked --test image_region_factory_tests` checks all
transforms, mutable-source snapshots, invalid arguments, collection and
fresh-process restore.

## Form and display-only items

The MIDlet bundle can construct and show a Form with plain StringItems.
The class hierarchy includes Screen and Item. A Form constructor can take
an Item array in display order. It accepts a null array as empty, copies
the item references and validates the whole array before assigning any owner.
A null element raises NullPointerException. A duplicate or already owned
item raises IllegalStateException. The application can append
an Item or a String, insert, replace, delete, clear, and retrieve items in
index order. Appending a String creates a guest StringItem with a null label.
Label and text getters return the stored guest String identities, and their
setters invalidate the containing Form if there is one.

An Item belongs to at most one Form. Duplicate insertion and replacement
with an already owned Item raise IllegalStateException. A null item raises
NullPointerException, and a bad index raises IndexOutOfBoundsException.
Failure preserves the list and ownership links. A removed item can be
inserted into either its previous Form or another Form.
[Form](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Form.html)
[Item](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Item.html)
[StringItem](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/StringItem.html)

Display.setCurrent uses the existing pending selection and foreground
authority. A live Form renders at the display boundary, without activating
Canvas callbacks. Its logical viewport reserves a row for a title and
scrolls wrapped text vertically using the platform up/down key codes.
This host layout uses the pinned bitmap font and provides a visible indication
when a title is truncated. Guest dimension queries describe the item area.
[Displayable](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html)
[MIDP 2.1 maintenance changes](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)

The scheduler's host inspection can obtain the current Displayable handle.
The VM heap owns title, text, label, item order and owner links. The
collector traces the same links, and scheduler checkpoint profile 36
validates reciprocal ownership and preserves the selected screen, pixels
and scroll position. The original Form MIDlet fixture exercises dynamic
list and text changes and a fresh-process checkpoint.

The static Form slice uses the default StringItem appearance. Application
subclasses of Form, StringItem and TextField retain their instance fields
beside the inherited state.

## TextField and item changes

A Form also admits TextField items. Guest methods support construction,
String access, size and capacity, and constraints. Capacity counts UTF-16
code units and Kilox assigns at most 4,096 units. A null String produces an
empty value. Changing capacity truncates the value when the resulting prefix
satisfies the constraint. An invalid prefix raises IllegalArgumentException
and preserves both the value and capacity. Changing constraints clears a
value incompatible with the newly assigned constraint. The runtime checks
NUMERIC and DECIMAL grammar. It preserves programmatic text for EMAILADDR,
PHONENUMBER and URL, for which this slice has no device input mode.
[TextField contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/TextField.html)

SchedulerMachine.visible_text_fields enumerates the shown Form's TextFields
in item order with session-scoped handles. HeadlessSession.edit_text_field
and MidletRuntime.edit_text_field commit a complete UTF-16 edit for a
foreground field. The MIDlet entry point requires an active MIDlet. A
pending UI callback defers another edit with ContextStillActive. UNEDITABLE
blocks user edits and uses dimmed text in the raster. Password text is
masked in the raster and omitted from field metadata. The guest String
remains part of the heap and checkpoint. The host supplies its own editor. Caret navigation, input
method hints, direct char-array editing and explicit layout remain open.

A changed value from the user delivers itemStateChanged(Item) to the
Form's registered ItemStateListener. Assignments from application code and
submissions of identical text leave that callback idle. Deliveries share
the LCDUI callback lane. Scheduler checkpoint profile 37 preserves the
value, constraints, Form listener, and any pending or running delivery.
Fresh-process tests restore both queued and partially executed callbacks
and compare their final state and pixels.
[ItemStateListener contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/ItemStateListener.html)

## ChoiceGroup selections

Forms admit ChoiceGroup items in EXCLUSIVE, MULTIPLE and POPUP modes.
Guest calls can construct groups with String and Image arrays, inspect and
edit the ordered elements, and read or change the selection using indexes
or boolean arrays. A nonempty exclusive or popup group always has one
selection. The host chooses the first element when construction or deletion
requires a default. The group retains up to 1,024 options. Per-option font
selection remains open.
[ChoiceGroup contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/ChoiceGroup.html)

The original Image identity is returned to guest code. The display retains
an immutable snapshot from the assignment of a mutable image, so subsequent
guest drawing into the source cannot change that option's appearance. The
Form raster shows a selection mark followed by the image and the text. The
headless viewport crops icons to a 16-pixel square and wraps choice text to
at most four lines. TEXT_WRAP_OFF requests one line with a truncation
indicator where space permits. A closed popup shows its currently selected
option. The host provides the picker.
[Choice rendering and selection contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Choice.html)

SchedulerMachine.visible_choice_groups supplies scoped handles and option
metadata for the foreground Form. HeadlessSession.select_choice and
MidletRuntime.select_choice commit a user selection by option index. Each
changed selection may deliver itemStateChanged on the same serialized lane
as TextField. Guest updates, duplicate selections and attempts to deselect
a single-selection group leave that callback idle. Scheduler checkpoint
profile 39 preserves each option, selection, image and Form reference and
validates the callback target and active state on restore.
[ItemStateListener contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/ItemStateListener.html)

## LCDUI List

A packaged MIDlet can construct `List` screens in the `EXCLUSIVE`,
`MULTIPLE` and `IMPLICIT` modes. List shares the Choice element
operations, fit policy and captured image behavior with ChoiceGroup.
The headless renderer draws the title and focused row and scrolls the
viewport to reveal that row. The host can inspect the visible rows and
perform the select action through `select_list_element`. Logical Up,
Down and Fire keys use the same selection and callback path.

An implicit List has one guest `List.SELECT_COMMAND` identity for the
suite. A replacement select command joins the regular command list.
Removing that command disables the select action. An empty List
suppresses the select command and still accepts other registered
commands. A select callback observes the committed selection through
the existing serialized command lane.

The checkpoint holds the displayable and its options, image identities,
selection, focus, scroll state and registered commands. A separate
process restores an implicit selection with its command delivery
queued, then reaches the same final image after keyboard selection and
multiselect changes. The List font preference and Ticker APIs remain
open. [MIDP 2.1 List API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/List.html)

## Alert presentation and dismissal

A MIDlet can show an Alert with text, an image and an AlertType. The
predefined AlertType objects and Alert.DISMISS_COMMAND keep stable guest
identities. The Alert keeps the source Image for getImage. Assigning a
mutable image captures an immutable copy for the display. Alert content
uses the host's fixed viewport and can scroll with the ordinary line keys.
The implementation default timeout is 2,000 milliseconds. Scrollable
content or two or more commands makes the Alert modal and getTimeout
reports FOREVER. The requested timeout is retained for later use.
[Alert and content contracts](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Alert.html)

Display.setCurrent(Alert, Displayable) supplies an explicit return screen.
The one-argument Display overload instead uses the previously current
screen. Neither overload can use another Alert as the automatic return
target. Replacing an Alert cancels its timeout. The countdown starts when
the Alert is shown and uses the session's virtual clock. Losing the host
foreground grant clears any pending countdown. On a later show the
runtime starts a fresh countdown for a timed Alert whose event has yet to
fire.
[Display transition contract](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Display.html)

An empty command list exposes the implicit DISMISS_COMMAND. Commands added
by the application take its place. A timeout or host command selection
uses the same command-delivery route. The default listener advances to the
return screen. A guest listener receives the selected Command and Alert
through the serialized LCDUI lane and controls subsequent navigation.
Scheduler checkpoint profile 40 includes the return target, deadline and
any in-flight delivery. AlertType sound and Gauge activity indicators
remain open.

## Canvas and Form commands

The MIDP 2.0 API contracts define command metadata, reference-based
registration, listener replacement and the two callback arguments.
Add registers each Command identity once. Remove ignores null and absent
commands, while add rejects null. Passing null to setCommandListener clears
the listener. [Command](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Command.html)
[Displayable](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html)
[CommandListener](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/CommandListener.html)

The host lists commands on the visible Canvas or Form in registration order
through SchedulerMachine.visible_commands. Each entry exposes a scoped handle,
UTF-16 labels, type and priority. HeadlessSession.activate_command and
MidletRuntime.activate_command accept the current displayable and Command handles.
The lifecycle entry point requires an active MIDlet. A busy UI reports
ContextStillActive, leaving retry and presentation to the host. Delivery shares
the LCDUI callback lane with paint, keys and visibility callbacks. Menu
placement, implicit List selection, and the full-screen soft-key behavior
added by MIDP 2.1 change 12 remain open. [LCDUI callback serialization](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/package-summary.html)
[MIDP 2.1 maintenance changes](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)

The Canvas owns its command and listener edges. An active delivery holds
its original receiver and command while the callback changes registration.
Scheduler checkpoint profile 30 records these IDs and validates their types,
the visible Canvas and the prepared callback context. The host reacquires
scoped handles after restore. The viewport profile preserves this command
state. The original command fixture tests callback identity, metadata,
serialization and fresh-process continuation.

Form command registration uses the same rules and callback lane as Canvas.
The Form retains the registered commands and command listener separately
from its item listener. A Form command section is present only when the
Form retains registrations or a command listener. A bit in the Form record
marks the section, so earlier Form records retain their encoding. An active
callback retains its original command and displayable after guest removal
or listener replacement. A packaged fixture verifies retention during
collection and resumes both registration and active delivery in fresh
processes.

## Canvas screen modes

`Canvas.setFullScreenMode(boolean)` changes the drawable area for Canvas and
GameCanvas. The headless display reserves a bottom command-label row in normal
mode when registered commands and sufficient height are available. The row
shows the highest-priority command's short label. Full-screen mode uses the
whole logical surface. Both modes expose the complete command list through
the host's command API. Mapping physical soft keys and presenting the MIDP 2.1
selection menu remain host integration work.

`getHeight()` reflects the current mode as soon as the call returns. A visible
Canvas receives a changed `sizeChanged` before its next paint, on the same
serialized callback lane. An invisible Canvas receives its current dimensions
before `showNotify`. Each paint lease keeps its original viewport until the
callback returns. Repaint and Graphics clipping stay within the drawable area.

Scheduler checkpoint profile 48 retains each Canvas mode and the last height
delivered to `sizeChanged`. Restore validates dimensions, dirty rectangles
and paint leases against the physical surface and the supported viewport
heights. Legacy Canvas checkpoints use the reported full height from their
original profile and schedule the normal viewport before repainting. The
[screen mode fixture](../tests/canvas_mode_tests.rs) resumes a suspended
full-screen size callback in a fresh process, checks screen pixels and returns
to normal mode through the same command.
[MIDP 2.0 Canvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)
[MIDP 2.1 maintenance change 12](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)

## Canvas pointer input

`MidletRuntime::enqueue_pointer` accepts press, drag and release events
with a virtual timestamp and signed coordinates relative to the Canvas.
The host maps device coordinates and classifies gesture phases. The logical
Canvas reports support through both pointer capability queries.

Pointer events share the bounded input queue with keys. They respect
enqueue order at equal timestamps and use the same serialized callback
lane. A due pointer event is delivered to the current visible Canvas.
Events due while no Canvas is visible are discarded. The protected default
callbacks have empty bodies.

Session checkpoint version 6 carries queued pointer coordinates and covers
active pointer callbacks. Older session queue formats continue to decode
as key-only queues. The [original pointer fixture](../tests/canvas_pointer_tests.rs)
restores a suspended press callback in a fresh process and compares the
final checkpoint after mixed key, drag and release input.
[MIDP 2.0 Canvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)

## GameCanvas buffers and keys

Each GameCanvas creates a white mutable buffer at the host's maximum drawable
dimensions. Its getGraphics calls return separate Graphics objects with
independent drawing state and a shared destination. The default paint method
draws this buffer through the supplied Graphics, including its clip and
translation. Full and regional flushes copy pixels synchronously within the
current visible viewport and leave the buffer intact. A flush on a hidden Canvas has
no effect. [MIDP 2.0 GameCanvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/GameCanvas.html)

The host can send ASCII 2, 4, 6, 8 and 5 for up, left, right, down and fire.
Logical codes -1 through -9 represent up, down, left, right, fire and game
keys A through D. Canvas `getGameAction(int)` uses this same mapping.
The other ASCII telephone keypad codes are valid and return zero.
`getKeyCode(int)` returns the canonical negative code for each game action.
Both methods throw `IllegalArgumentException` for an invalid argument.
MIDP 2.1 permits some devices to change the mapping when keypad availability
changes. Kilox keeps one mapping for its logical keypad.
[Canvas API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)
[MIDP 2.1 maintenance rule 5](https://jcp.org/aboutJava/communityprocess/maintenance/jsr118/JSR_118_MR2_Changelog.pdf)

A GameCanvas tracks each physical alias separately. Its polling mask uses
the same game actions as Canvas and reports actions that are held or latched
by a press since the last poll. Polling clears only the latches.
Key state starts empty when shown. With suppression enabled, mapped game
keys update polling state on the LCDUI event lane while ordinary press and
release callbacks continue. The host input model has no key-repeat events.

Scheduler checkpoint profile 33 keeps the buffer identity, key state and
suppression setting with the Canvas. Restore checks the buffer type,
dimensions and identity before changing the target. The original MIDlet
fixture exercises inherited buffer painting, independent Graphics state,
full and clipped flush, and a pressed-and-released key that remains latched across
fresh-process recovery. The key mapping fixture also restores held aliases and
caught argument exceptions. Native device input adapters, variable drawable
geometry and the remaining Game API classes are outside this slice.
