// SPDX-License-Identifier: GPL-3.0-only
use kilox::graphics::image::{PngDecodeError, RasterImage, MAX_ENCODED_PNG_BYTES};
use kilox::graphics::{Graphics, GraphicsError, GraphicsState, ImageAnchor, Region, RgbLayout};
use kilox::surface::{Point, Surface};

#[path = "../fixtures/png/cases.rs"]
mod cases;

fn fixture(name: &str) -> &'static [u8] {
    cases::CASES
        .iter()
        .find(|case| case.name == name)
        .unwrap()
        .bytes
}

#[test]
fn original_png_matrix_decodes_to_immutable_exact_argb() {
    for case in cases::CASES {
        assert_eq!(
            RasterImage::png_dimensions(case.bytes),
            Ok(case.dimensions),
            "{}",
            case.name
        );
        let image = RasterImage::from_png(case.bytes)
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
        assert!(!image.is_mutable(), "{}", case.name);
        assert_eq!(
            image.surface().dimensions(),
            case.dimensions,
            "{}",
            case.name
        );
        match case.expected {
            cases::Expected::Pixels(expected) => {
                assert_eq!(image.surface().pixels(), expected, "{}", case.name)
            }
            cases::Expected::Repeat(expected) => assert!(
                image.surface().pixels().iter().all(|p| *p == expected),
                "{}",
                case.name
            ),
        }
    }
}

#[test]
fn png_alpha_categories_survive_readback_and_source_over_drawing() {
    let mut image = RasterImage::from_png(fixture("rgba16-alpha-categories.png")).unwrap();
    let expected = [
        0x00ff_0000,
        0x01ff_0000,
        0x80ff_0000,
        0xfeff_0000,
        0xffff_0000,
    ];
    let mut readback = [0; 5];
    image
        .read_rgb(
            &mut readback,
            RgbLayout {
                offset: 0,
                scanlength: 5,
            },
            Region {
                x: 0,
                y: 0,
                width: 5,
                height: 1,
            },
        )
        .unwrap();
    assert_eq!(readback, expected);
    let mut state = GraphicsState::new(image.surface());
    assert!(matches!(
        image.bind_graphics(&mut state),
        Err(GraphicsError::ImmutableImage)
    ));
    assert_eq!(image.surface().pixels(), &expected);
    let mut target = Surface::new(5, 1, 0xff00_00ff).unwrap();
    let mut state = GraphicsState::new(&target);
    Graphics::bind(&mut target, &mut state)
        .unwrap()
        .draw_image(image.surface(), Point { x: 0, y: 0 }, ImageAnchor::TOP_LEFT)
        .unwrap();
    assert_eq!(
        target.pixels(),
        &[
            0xff00_00ff,
            0xff01_00fe,
            0xff80_007f,
            0xfffe_0001,
            0xffff_0000
        ]
    );
}

fn chunk(data: &[u8], kind: &[u8; 4]) -> std::ops::Range<usize> {
    let mut offset = 8;
    while offset < data.len() {
        let size = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
        let end = offset + 12 + size;
        if &data[offset + 4..offset + 8] == kind {
            return offset..end;
        }
        offset = end;
    }
    panic!("missing chunk {kind:?}");
}

fn repair_crc(data: &mut [u8], range: std::ops::Range<usize>) {
    let crc = rawzip::crc32(&data[range.start + 4..range.end - 4]);
    data[range.end - 4..range.end].copy_from_slice(&crc.to_be_bytes());
}

fn ancillary() -> Vec<u8> {
    let mut bytes = b"\0\0\0\0vpAg\0\0\0\0".to_vec();
    repair_crc(&mut bytes, 0..12);
    bytes
}

#[test]
fn retained_chunk_crcs_and_zlib_adler_are_checked() {
    let original = fixture("color3-depth8.png");
    for kind in [b"IHDR", b"PLTE", b"tRNS", b"IDAT", b"IEND"] {
        let mut damaged = original.to_vec();
        let range = chunk(&damaged, kind);
        damaged[range.end - 1] ^= 1;
        assert_eq!(
            RasterImage::from_png(&damaged),
            Err(PngDecodeError::InvalidData),
            "{kind:?}"
        );
    }
    let mut damaged = fixture("deflate-stored.png").to_vec();
    let range = chunk(&damaged, b"IDAT");
    damaged[range.end - 5] ^= 1;
    repair_crc(&mut damaged, range);
    assert_eq!(
        RasterImage::from_png(&damaged),
        Err(PngDecodeError::InvalidData)
    );
}

#[test]
fn ignored_metadata_cannot_hide_invalid_critical_chunk_order() {
    let original = fixture("rgba8-filters-split.png");
    let idat = chunk(original, b"IDAT");
    let mut interleaved = original.to_vec();
    interleaved.splice(idat.end..idat.end, ancillary());
    assert_eq!(
        RasterImage::from_png(&interleaved),
        Err(PngDecodeError::InvalidData)
    );
    let mut before_header = original.to_vec();
    before_header.splice(8..8, ancillary());
    assert_eq!(
        RasterImage::from_png(&before_header),
        Err(PngDecodeError::InvalidData)
    );
    let mut duplicate = original.to_vec();
    duplicate.splice(33..33, original[8..33].iter().copied());
    assert_eq!(
        RasterImage::from_png(&duplicate),
        Err(PngDecodeError::InvalidData)
    );
    let mut unknown_critical = original.to_vec();
    let mut extra = ancillary();
    extra[4] = b'V';
    repair_crc(&mut extra, 0..12);
    unknown_critical.splice(33..33, extra);
    assert_eq!(
        RasterImage::from_png(&unknown_critical),
        Err(PngDecodeError::InvalidData)
    );
}

#[test]
fn truncated_overlong_and_oversized_pngs_fail_explicitly() {
    let original = fixture("deflate-stored.png");
    let idat = chunk(original, b"IDAT");
    for length in [
        0,
        7,
        32,
        33,
        idat.start + 7,
        idat.end - 1,
        original.len() - 1,
        original.len() - 12,
    ] {
        assert_eq!(
            RasterImage::from_png(&original[..length]),
            Err(PngDecodeError::InvalidData),
            "length {length}"
        );
    }
    assert_eq!(RasterImage::png_dimensions(&original[..33]), Ok((3, 2)));
    let mut long_chunk = original.to_vec();
    long_chunk[idat.start..idat.start + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(
        RasterImage::from_png(&long_chunk),
        Err(PngDecodeError::InvalidData)
    );
    assert_eq!(
        RasterImage::from_png(&vec![0; MAX_ENCODED_PNG_BYTES + 1]),
        Err(PngDecodeError::LimitsExceeded)
    );
    for (width, height, depth, color, expected) in [
        (1_048_577u32, 1u32, 8, 6, PngDecodeError::LimitsExceeded),
        (0, 1, 8, 6, PngDecodeError::InvalidData),
        (1, 1, 4, 6, PngDecodeError::InvalidData),
    ] {
        let mut header = original[..33].to_vec();
        header[16..20].copy_from_slice(&width.to_be_bytes());
        header[20..24].copy_from_slice(&height.to_be_bytes());
        header[24] = depth;
        header[25] = color;
        repair_crc(&mut header, 8..33);
        assert_eq!(RasterImage::from_png(&header), Err(expected));
    }
}

#[test]
fn png_embedded_in_a_larger_buffer_ends_at_iend() {
    let original = fixture("deflate-stored.png");
    let mut packed = original.to_vec();
    packed.extend_from_slice(b"application data following the PNG");
    assert_eq!(
        RasterImage::from_png(&packed),
        RasterImage::from_png(original)
    );
    packed[original.len() - 1] ^= 1;
    assert_eq!(
        RasterImage::from_png(&packed),
        Err(PngDecodeError::InvalidData)
    );
}
