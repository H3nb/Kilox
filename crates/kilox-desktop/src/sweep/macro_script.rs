// SPDX-License-Identifier: GPL-3.0-only
//! Lightweight scripted input macro parser and tick dispatcher for automated
//! smoke tests and commercial MIDlet sweeps.

use kilox::session::{KeyInput, PointerInput};
use kilox::surface::Point;
use serde::{Deserialize, Serialize};

use crate::keymap::{KEY_DOWN, KEY_FIRE, KEY_GAME_C, KEY_GAME_D, KEY_LEFT, KEY_RIGHT, KEY_UP};
use crate::session::DesktopSession;

const DEFAULT_HOLD_TICKS: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroAction {
    Key(i32),
    Softkey(usize),
    Tap { x: i32, y: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStep {
    pub tick: u32,
    pub hold_ticks: u32,
    pub action: MacroAction,
}

/// Ordered list of timed inputs applied deterministically during headless ticks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputMacro {
    pub steps: Vec<MacroStep>,
}

impl InputMacro {
    /// Parses a comma-separated input schedule such as:
    /// `30:fire,60:down,90:soft1,110:tap:120:160`
    pub fn parse(spec: &str) -> Result<Self, String> {
        let mut steps = Vec::new();
        for raw_item in spec.split(',') {
            let item = raw_item.trim();
            if item.is_empty() {
                continue;
            }
            let Some((tick_str, rest)) = item.split_once(':') else {
                return Err(format!(
                    "invalid macro entry '{item}': expected '<tick>:<action>'"
                ));
            };
            let tick: u32 = tick_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid macro tick '{tick_str}' in '{item}'"))?;
            let action = parse_action(rest.trim())?;
            steps.push(MacroStep {
                tick,
                hold_ticks: DEFAULT_HOLD_TICKS,
                action,
            });
        }
        steps.sort_by_key(|step| step.tick);
        Ok(Self { steps })
    }

    /// Dispatches any press/release events scheduled for `tick`.
    pub fn apply_tick(&self, tick: u32, session: &mut DesktopSession) {
        let profile = session.runtime().device_profile();
        for step in &self.steps {
            let release_tick = step.tick.saturating_add(step.hold_ticks);
            match &step.action {
                MacroAction::Key(code) => {
                    let mapped = profile.map_canonical_key(*code);
                    if tick == step.tick {
                        session.enqueue_key(KeyInput::Pressed(mapped));
                    } else if tick == release_tick {
                        session.enqueue_key(KeyInput::Released(mapped));
                    }
                }
                MacroAction::Softkey(slot) => {
                    let key_code = if *slot == 0 {
                        profile.softkey_left_code()
                    } else {
                        profile.softkey_right_code()
                    };
                    if tick == step.tick {
                        if !session.activate_softkey(*slot) {
                            session.enqueue_key(KeyInput::Pressed(key_code));
                        }
                    } else if tick == release_tick {
                        session.enqueue_key(KeyInput::Released(key_code));
                    }
                }
                MacroAction::Tap { x, y } => {
                    if tick == step.tick {
                        session.enqueue_pointer(PointerInput::Pressed(Point { x: *x, y: *y }));
                    } else if tick == release_tick {
                        session.enqueue_pointer(PointerInput::Released(Point { x: *x, y: *y }));
                    }
                }
            }
        }
    }
}

fn parse_action(raw: &str) -> Result<MacroAction, String> {
    let lower = raw.to_ascii_lowercase();
    if let Some(coords) = lower.strip_prefix("tap:") {
        let Some((xs, ys)) = coords.split_once(':') else {
            return Err(format!(
                "invalid tap action '{raw}': expected 'tap:<x>:<y>'"
            ));
        };
        let x: i32 = xs
            .parse()
            .map_err(|_| format!("invalid tap x coordinate '{xs}'"))?;
        let y: i32 = ys
            .parse()
            .map_err(|_| format!("invalid tap y coordinate '{ys}'"))?;
        return Ok(MacroAction::Tap { x, y });
    }

    match lower.as_str() {
        "up" => Ok(MacroAction::Key(KEY_UP)),
        "down" => Ok(MacroAction::Key(KEY_DOWN)),
        "left" => Ok(MacroAction::Key(KEY_LEFT)),
        "right" => Ok(MacroAction::Key(KEY_RIGHT)),
        "fire" | "ok" | "enter" | "select" => Ok(MacroAction::Key(KEY_FIRE)),
        "soft1" | "lsk" | "soft_left" => Ok(MacroAction::Softkey(0)),
        "soft2" | "rsk" | "soft_right" => Ok(MacroAction::Softkey(1)),
        "c" | "game_c" => Ok(MacroAction::Key(KEY_GAME_C)),
        "d" | "game_d" => Ok(MacroAction::Key(KEY_GAME_D)),
        "*" | "star" => Ok(MacroAction::Key(i32::from(b'*'))),
        "#" | "pound" | "hash" => Ok(MacroAction::Key(i32::from(b'#'))),
        single if single.len() == 1 && single.as_bytes()[0].is_ascii_digit() => {
            Ok(MacroAction::Key(i32::from(single.as_bytes()[0])))
        }
        _ => Err(format!(
            "unknown macro action '{raw}' (expected up/down/left/right/fire/soft1/soft2/0-9/*/#/c/d/tap:x:y)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sorted_key_softkey_and_tap_actions() {
        let parsed = InputMacro::parse("60:down, 20:FIRE, 40:soft1, 80:5, 95:tap:120:160").unwrap();
        assert_eq!(parsed.steps.len(), 5);
        assert_eq!(parsed.steps[0].tick, 20);
        assert_eq!(parsed.steps[0].action, MacroAction::Key(KEY_FIRE));
        assert_eq!(parsed.steps[1].action, MacroAction::Softkey(0));
        assert_eq!(parsed.steps[2].action, MacroAction::Key(KEY_DOWN));
        assert_eq!(parsed.steps[3].action, MacroAction::Key(i32::from(b'5')));
        assert_eq!(parsed.steps[4].action, MacroAction::Tap { x: 120, y: 160 });
    }

    #[test]
    fn rejects_malformed_macro_specs() {
        assert!(InputMacro::parse("abc:fire").is_err());
        assert!(InputMacro::parse("10").is_err());
        assert!(InputMacro::parse("10:unknown_key").is_err());
        assert!(InputMacro::parse("10:tap:50").is_err());
    }
}
