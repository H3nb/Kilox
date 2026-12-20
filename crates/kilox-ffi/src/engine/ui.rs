// SPDX-License-Identifier: MPL-2.0
use crate::{DisplayableKind, FfiError, KiloxEngine};
use kilox::execution::{midp::*, HostObjectHandle};

/// Opaque session-scoped authorization for the observed command ordering.
#[derive(Clone, PartialEq, Eq)]
pub struct ScreenRevision {
    epoch: u64,
    screen: Option<HostObjectHandle>,
    commands: Vec<HostObjectHandle>,
}
impl std::fmt::Debug for ScreenRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ScreenRevision(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CommandInfo {
    pub slot: usize,
    pub label: String,
    pub long_label: Option<String>,
    /// MIDP Command constant (1 Screen through 8 Item).
    pub command_type: i32,
    pub priority: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct UiSnapshot {
    pub revision: ScreenRevision,
    pub kind: DisplayableKind,
    pub title: Option<String>,
    pub commands: Vec<CommandInfo>,
}

impl KiloxEngine {
    /// Borrow short UTF-16 labels in activation order without constructing
    /// a full snapshot when polling a host window title or softkey bar.
    pub fn visible_command_labels(&self) -> impl Iterator<Item = &[u16]> {
        self.runtime
            .session()
            .scheduler()
            .visible_commands()
            .map(|cmd| cmd.short_label)
    }

    /// Copies foreground metadata on demand in the runtime's command order.
    pub fn ui_snapshot(&self) -> UiSnapshot {
        let s = self.runtime.session().scheduler();
        let (epoch, kind, title) = s.display_summary();
        let mut revision = ScreenRevision {
            epoch,
            screen: s.current_displayable(),
            commands: Vec::new(),
        };
        let commands = s
            .visible_commands()
            .enumerate()
            .map(|(slot, c)| {
                revision.commands.push(c.handle);
                CommandInfo {
                    slot,
                    label: String::from_utf16_lossy(c.short_label),
                    long_label: c.long_label.map(String::from_utf16_lossy),
                    command_type: c.command_type,
                    priority: c.priority,
                }
            })
            .collect();
        UiSnapshot {
            revision,
            kind,
            title: title.map(String::from_utf16_lossy),
            commands,
        }
    }

    /// Returns false for stale selections, changed command order or missing slots.
    pub fn activate_command(
        &mut self,
        revision: &ScreenRevision,
        slot: usize,
    ) -> Result<bool, FfiError> {
        let s = self.runtime.session().scheduler();
        if s.current_displayable() != revision.screen
            || s.display_summary().0 != revision.epoch
            || !s
                .visible_commands()
                .map(|c| c.handle)
                .eq(revision.commands.iter().copied())
        {
            return Ok(false);
        }
        self.activate_visible_command(slot)
    }
}
