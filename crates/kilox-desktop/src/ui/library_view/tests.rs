// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/wall-clock-midlet.jar")
}

#[test]
fn stale_scan_is_discarded_and_direct_launch_survives_replacement() {
    let ctx = egui::Context::default();
    let prefs = DesktopPrefs::default();
    let path = fixture();
    let mut view = LibraryViewState::default();
    let (tx, rx) = mpsc::sync_channel(1);
    view.scan = Some(rx);
    view.ensure_entry_loaded(&path, &prefs);
    view.rescan();
    tx.send(ScanUpdate::Complete(Scan {
        entries: Vec::new(),
        unavailable: 7,
    }))
    .unwrap();
    view.poll(&prefs, &ctx);
    assert!(view.warning.is_none());
    assert!(view.scan.is_some());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while view.scan.is_some() {
        assert!(std::time::Instant::now() < deadline);
        view.poll(&prefs, &ctx);
        thread::yield_now();
    }
    assert_eq!(view.entries.len(), 1);
    assert!(
        matches!(LibraryViewState::launch_entry(&view.entries[0]),LibraryAction::Launch{jar_path,..} if jar_path==path)
    );
}

#[test]
fn grid_uploads_only_visible_icons_and_search_uses_cached_paths() {
    let path = fixture();
    let mut view = LibraryViewState::default();
    let mut entry = inspect_jar_entry(&path, None, normalize_game_key(&path)).unwrap();
    entry.icon = Some(crate::library::DecodedIcon {
        width: 3,
        height: 4,
        rgba: vec![255; 48],
    });
    for i in 0..1000 {
        entry.key = i.to_string();
        view.entries.push(entry.clone());
    }
    view.search = "WALL-CLOCK-midlet.jar".into();
    view.refilter();
    assert_eq!(view.matches.len(), 1000);
    let ctx = egui::Context::default();
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(680., 520.),
            )),
            ..Default::default()
        },
        |ui| {
            view.show(ui, &mut DesktopPrefs::default(), &mut Settings::default());
        },
    );
    assert!((1..=14).contains(&view.icons.len()));
    let id = view.icons[&0].id();
    let cards: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == theme::PANEL && r.rect.height() == 106. => {
                Some(r.rect)
            }
            _ => None,
        })
        .collect();
    assert!(cards.len() >= 2);
    assert_eq!(cards[0].top(), cards[1].top());
    assert!(cards[0].right() < cards[1].left());
    let icon = output
        .shapes
        .iter()
        .find_map(|p| match &p.shape {
            egui::Shape::Rect(r) if r.fill_texture_id() == id => Some(r.rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(icon.size(), vec2(42., 56.));
    assert!(cards[0].contains_rect(icon));
    view.search = "missing-vendor".into();
    view.refilter();
    assert!(view.matches.is_empty());
}

#[test]
fn recent_files_restore_cards_without_a_library_folder() {
    let ctx = egui::Context::default();
    let prefs = DesktopPrefs {
        recent_jars: vec![fixture()],
        ..DesktopPrefs::default()
    };
    let mut view = LibraryViewState::new(&prefs);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while view.pending || view.scan.is_some() {
        assert!(std::time::Instant::now() < deadline);
        view.poll(&prefs, &ctx);
        thread::yield_now();
    }
    assert_eq!(view.recent, [Some(0)]);
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.entries[0].jar_path, fixture());
}

#[test]
fn recent_icons_are_indexed_before_the_full_scan_and_are_not_duplicated() {
    let prefs = DesktopPrefs {
        library_dirs: vec![fixture()],
        recent_jars: vec![fixture()],
        ..DesktopPrefs::default()
    };
    let ctx = egui::Context::default();
    let mut view = LibraryViewState::new(&prefs);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut preview_seen = false;
    while view.pending || view.scan.is_some() {
        assert!(std::time::Instant::now() < deadline);
        view.poll(&prefs, &ctx);
        preview_seen |= view.scan.is_some() && view.recent == [Some(0)];
        thread::yield_now();
    }
    assert!(preview_seen);
    assert_eq!(view.entries.len(), 1);
    assert_eq!(view.recent, [Some(0)]);
}
