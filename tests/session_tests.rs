// SPDX-License-Identifier: GPL-3.0-only
use j2me_vm::{
    execution::{CheckpointError, SchedulerRunStop, SchedulerTerminalOutcome},
    session::{HeadlessSession, SessionError},
    surface::{Point, Rect, Surface, SurfaceError},
};
use rawzip::ZipArchive;

const JAR: &[u8] = include_bytes!("fixtures/session-archive.jar");
const ROOTS: &[(&[u8], &[u8], &[u8])] = &[
    (b"BundleRoot", b"process", b"()I"),
    (b"BundleBackground", b"process", b"()I"),
];

#[test]
fn package_scheduler_and_pixels_continue_from_one_image() {
    let mut original = HeadlessSession::new(JAR, ROOTS, Surface::new(3, 2, 0).unwrap()).unwrap();
    let color = u32::from_be_bytes(
        original
            .resource("color.bin")
            .unwrap()
            .unwrap()
            .as_ref()
            .try_into()
            .unwrap(),
    );
    original.surface_mut().fill(
        Rect {
            origin: Point { x: 1, y: 0 },
            width: 2,
            height: 2,
        },
        color,
    );
    let image = nested_checkpoint(&mut original);

    let mut restored = HeadlessSession::new(JAR, ROOTS, Surface::new(1, 1, 99).unwrap()).unwrap();
    restored.restore_checkpoint(&image).unwrap();
    assert_eq!(restored.checkpoint().unwrap(), image);
    assert_eq!(restored.surface().dimensions(), (3, 2));
    assert_eq!(
        restored.surface().pixels(),
        &[0, color, color, 0, color, color]
    );
    assert_eq!(restored.run(20_000), SchedulerRunStop::Complete);
    assert_eq!(
        restored.scheduler().thread_terminal_outcome(1),
        Some(SchedulerTerminalOutcome::Returned(47))
    );
    assert_eq!(
        restored.scheduler().thread_terminal_outcome(2),
        Some(SchedulerTerminalOutcome::Returned(7))
    );
}

#[test]
fn rejected_candidates_preserve_scheduler_and_surface() {
    let mut source = HeadlessSession::new(JAR, ROOTS, Surface::new(3, 2, 17).unwrap()).unwrap();
    let image = nested_checkpoint(&mut source);
    let mut target = HeadlessSession::new(JAR, ROOTS, Surface::new(2, 1, 99).unwrap()).unwrap();
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();

    let mut invalid_dimensions = image.clone();
    invalid_dimensions[46..50].copy_from_slice(&u32::MAX.to_be_bytes());
    refresh_crc(&mut invalid_dimensions);
    assert_eq!(
        target.restore_checkpoint(&invalid_dimensions),
        Err(SessionError::Surface(SurfaceError::InvalidDimensions))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let mut invalid_core = image.clone();
    invalid_core[54] ^= 1;
    refresh_crc(&mut invalid_core);
    assert_eq!(
        target.restore_checkpoint(&invalid_core),
        Err(SessionError::CoreCheckpoint(CheckpointError::InvalidHeader))
    );
    assert_eq!(target.checkpoint().unwrap(), before);

    let jar = changed_color();
    let mut target = HeadlessSession::new(&jar, ROOTS, Surface::new(2, 1, 99).unwrap()).unwrap();
    assert_eq!(target.run(20_000), SchedulerRunStop::Complete);
    let before = target.checkpoint().unwrap();
    assert_eq!(
        target.resource("color.bin").unwrap().unwrap().as_ref(),
        &[0, 0, 0, 0]
    );
    assert_eq!(
        target.restore_checkpoint(&image),
        Err(SessionError::PackageMismatch)
    );
    assert_eq!(target.checkpoint().unwrap(), before);
}

fn nested_checkpoint(session: &mut HeadlessSession<'_>) -> Vec<u8> {
    for _ in 0..2_000 {
        if session
            .scheduler()
            .thread_frames(1)
            .is_some_and(|frames| frames.len() == 3)
        {
            if let Ok(image) = session.checkpoint() {
                return image;
            }
        }
        session.step();
    }
    panic!("expected a checkpointable nested call");
}

fn refresh_crc(image: &mut [u8]) {
    let (body, crc) = image.split_last_chunk_mut::<4>().unwrap();
    *crc = rawzip::crc32(body).to_be_bytes();
}

fn changed_color() -> Vec<u8> {
    let archive = ZipArchive::from_slice(JAR).unwrap();
    let header = archive
        .entries()
        .map(Result::unwrap)
        .find(|header| header.file_path().as_bytes() == b"color.bin")
        .unwrap();
    let entry = archive.get_entry(header.wayfinder()).unwrap();
    let (start, end) = entry.compressed_data_range();
    let local_crc = header.local_header_offset() as usize + 14;
    let central_crc = header.central_directory_offset() as usize + 16;
    let mut changed = JAR.to_vec();
    changed[start as usize..end as usize].fill(0);
    let crc = rawzip::crc32(&[0; 4]).to_le_bytes();
    for offset in [local_crc, central_crc] {
        changed[offset..offset + 4].copy_from_slice(&crc);
    }
    changed
}
