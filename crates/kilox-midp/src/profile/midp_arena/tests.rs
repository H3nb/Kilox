// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn profile_arena_matches_lowest_hole_model_across_restore_and_reclaim() {
    let mut arena = MidpObjectArena::new();
    let mut model = Vec::<Option<DisplayProfile>>::new();
    let mut seed = 17u32;
    for n in 1..=4096 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let slot = (seed >> 16) as usize % 97;
        let display = DisplayProfile {
            midlet: ObjectId(n),
        };
        match seed % 5 {
            0 | 1 => {
                let next = model
                    .iter()
                    .position(Option::is_none)
                    .unwrap_or(model.len());
                assert_eq!(arena.insert_display(display.clone()) as usize, next);
                if next == model.len() {
                    model.push(None);
                }
                model[next] = Some(display);
            }
            2 => {
                if model.len() <= slot {
                    model.resize(slot + 1, None);
                }
                let vacant = model[slot].is_none();
                assert_eq!(
                    arena.place_display(slot as u32, display.clone()).unwrap(),
                    vacant
                );
                if vacant {
                    model[slot] = Some(display.clone());
                }
                assert!(!arena.place_display(slot as u32, display).unwrap());
            }
            _ => {
                let index = if seed % 5 == 3 {
                    model.len().saturating_sub(1)
                } else {
                    slot
                };
                arena.reclaim(TAG_DISPLAY, index as u32);
                if let Some(entry) = model.get_mut(index) {
                    *entry = None;
                }
                while model.last().is_some_and(Option::is_none) {
                    model.pop();
                }
            }
        }
        assert_eq!(arena.displays(), model);
        if n % 97 == 0 {
            let mut restored = MidpObjectArena::new();
            for (i, entry) in model.iter().enumerate().rev() {
                if let Some(value) = entry {
                    assert!(restored.place_display(i as u32, value.clone()).unwrap());
                }
            }
            assert_eq!(restored, arena);
            arena = restored;
        }
    }
}
