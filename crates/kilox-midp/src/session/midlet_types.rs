// SPDX-License-Identifier: MPL-2.0
use super::{MidletHeapLimits, MidletHeapProfile, SessionError, TimelineError};
use crate::archive::ArchiveLimits;
use crate::descriptor::{DescriptorError, PackageMatchError};
use crate::execution::{MidletNotification, ObjectId, SchedulerActivationError, SchedulerFailure};
use crate::records::RecordLimits;

#[allow(unused_imports)]
use crate::profile::extensions::*;
/// Package, guest heap, and RMS storage limits chosen by the host for a MIDlet.
#[derive(Debug, Default, Clone, Copy)]
pub struct MidletLimits {
    pub archive: ArchiveLimits,
    pub heap: MidletHeapLimits,
    pub records: RecordLimits,
}

impl MidletLimits {
    /// Admission policy shared by desktop and the embedding facade.
    pub fn frontend_defaults() -> Self {
        Self {
            archive: ArchiveLimits {
                archive_bytes: 64 * 1024 * 1024,
                expanded_bytes: 256 * 1024 * 1024,
                ..ArchiveLimits::default()
            },
            heap: MidletHeapProfile::Large.into(),
            records: RecordLimits::large(),
        }
    }
}

impl From<MidletHeapProfile> for MidletLimits {
    fn from(profile: MidletHeapProfile) -> Self {
        Self {
            heap: profile.into(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletState {
    Paused,
    Active,
    Destroyed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletOperation {
    Construct,
    Start,
    Pause,
    Destroy { unconditional: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletFault {
    Execution(SchedulerFailure),
    UnsupportedException(ObjectId),
    Activation(SchedulerActivationError),
    InvalidCompletion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletPackageError {
    Descriptor(DescriptorError),
    Match(PackageMatchError),
    MissingAttribute(&'static str),
    UnsupportedConfiguration,
    UnsupportedProfile,
    UnsupportedRuntimeEnvironment,
    InvalidEntryNumber,
    MissingEntry(u16),
    InvalidEntry(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MidletError {
    Package(MidletPackageError),
    Session(SessionError),
    Timeline(TimelineError),
    Activation(SchedulerActivationError),
    InvalidState,
    TransitionPending,
    Fault(MidletFault),
}

#[derive(Clone, Copy)]
pub(super) struct Lifecycle {
    pub(super) state: Option<MidletState>,
    pub(super) pending: Option<MidletOperation>,
    pub(super) notified_state: Option<MidletState>,
    pub(super) resume_requested: bool,
}

impl Lifecycle {
    pub(super) fn notify(&mut self, notification: MidletNotification) {
        if self.state == Some(MidletState::Destroyed) {
            return;
        }
        match notification {
            MidletNotification::Paused if self.state == Some(MidletState::Active) => {
                self.state = Some(MidletState::Paused);
                self.notified_state = Some(MidletState::Paused);
            }
            MidletNotification::Destroyed => {
                self.state = Some(MidletState::Destroyed);
                self.notified_state = Some(MidletState::Destroyed);
                self.resume_requested = false;
            }
            MidletNotification::ResumeRequested => self.resume_requested = true,
            MidletNotification::Paused => {}
            _ => {}
        }
    }
}

pub(super) fn trim_attribute(value: &str) -> &str {
    value.trim_matches([' ', '\t'])
}

pub(super) fn parse_entry(entry: &str) -> Option<(&str, &str, &str)> {
    let mut fields = entry.split(',').map(trim_attribute);
    let name = fields.next()?;
    let icon = fields.next()?;
    let class = fields.next()?;
    if name.is_empty() || fields.next().is_some() {
        return None;
    }
    let identifier_start = |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$');
    class
        .split('.')
        .all(|component| {
            let mut bytes = component.bytes();
            bytes.next().is_some_and(identifier_start)
                && bytes.all(|byte| identifier_start(byte) || byte.is_ascii_digit())
        })
        .then_some((name, icon, class))
}
