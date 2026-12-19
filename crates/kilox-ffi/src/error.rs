// SPDX-License-Identifier: MPL-2.0
use crate::{
    ArchiveError, DescriptorError, FfiError, ManifestError, MidletError, MidletPackageError,
    PackageMatchError, PackageProgramError, PrepareErrorKind, RecordError, RecordSlotError,
    RecordStorageError, ReferenceProgramError, SchedulerActivationError, SessionError,
    SnapshotError, SurfaceError, TimelineError,
};

/// Stable categories for host decisions. Match the original [FfiError] for details.
/// A category alone cannot determine whether retrying a particular operation is safe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Correct the package, resource or configuration before retrying.
    InvalidInput,
    /// Finish startup or a pending transition before retrying the request.
    InvalidState,
    /// The convenience constructor returned no engine. Prepare and advance instead.
    StartupPending,
    /// Execution has faulted. Restore a good checkpoint or replace the engine.
    GuestFault,
    /// Supply the required host service, resume or change the request.
    Host,
    /// Reduce input or resource use. A running call may already have advanced time.
    Limit,
    /// Check the RMS image, attachment and backend. Failed restore preserves the session.
    Storage,
    /// Check compatibility or save at a safe point. Failed restore preserves the session.
    Snapshot,
    /// Bank rejection preserves the previous bank. Playback reporting can fail
    /// after guest progress. Inspect the cause before continuing.
    Audio,
}

impl FfiError {
    /// Classifies without discarding the typed cause. A terminal guest fault takes
    /// priority over its underlying cause, including exhausted guest resources.
    pub fn kind(&self) -> ErrorKind {
        use ErrorKind::*;
        match self {
            Self::InvalidLocale | Self::PackageMismatch => InvalidInput,
            Self::Surface(SurfaceError::AllocationFailed) => Limit,
            Self::Surface(_) => InvalidInput,
            Self::NotBooted => InvalidState,
            Self::BootWaiting | Self::BootIncomplete => StartupPending,
            Self::HostPrecondition(_) | Self::Readback(_) => Host,
            Self::Audio(_) | Self::PlaybackReport(_) => Audio,
            Self::Snapshot(SnapshotError::RecordStorageCommit) => Storage,
            Self::Snapshot(SnapshotError::LimitExceeded | SnapshotError::AllocationFailed) => Limit,
            Self::Snapshot(_) => Snapshot,
            Self::Storage(
                RecordSlotError::AllocationFailed
                | RecordSlotError::Records(
                    RecordError::AllocationFailed | RecordError::LimitExceeded,
                )
                | RecordSlotError::Storage(
                    RecordStorageError::AllocationFailed | RecordStorageError::LimitExceeded,
                ),
            ) => Limit,
            Self::Storage(_) => Storage,
            Self::Timeline(error) | Self::Midlet(MidletError::Timeline(error)) => match error {
                TimelineError::QueueFull
                | TimelineError::AllocationFailed
                | TimelineError::TimeLimit => Limit,
                TimelineError::Paused | TimelineError::PointerUnavailable => Host,
                _ => InvalidInput,
            },
            Self::Midlet(error) => midlet_kind(error),
        }
    }
}

fn midlet_kind(error: &MidletError) -> ErrorKind {
    use ErrorKind::*;
    use SchedulerActivationError as Activation;
    match error {
        MidletError::Fault(_) => GuestFault,
        MidletError::Activation(Activation::Paused) => Host,
        MidletError::Activation(
            Activation::AllocationFailed
            | Activation::ContextLimit
            | Activation::FrameLimit
            | Activation::IdExhausted,
        ) => Limit,
        MidletError::Package(MidletPackageError::Descriptor(
            DescriptorError::TooLarge | DescriptorError::TooManyAttributes,
        )) => Limit,
        MidletError::Package(MidletPackageError::Match(
            PackageMatchError::Archive(e) | PackageMatchError::Manifest(ManifestError::Archive(e)),
        ))
        | MidletError::Session(
            SessionError::Archive(e)
            | SessionError::Manifest(ManifestError::Archive(e))
            | SessionError::Program(PackageProgramError::Archive(e)),
        ) => match e {
            ArchiveError::AllocationFailed | ArchiveError::LimitExceeded => Limit,
            _ => InvalidInput,
        },
        MidletError::Session(SessionError::Program(PackageProgramError::Program(
            ReferenceProgramError::InputTooLarge | ReferenceProgramError::AllocationFailed,
        ))) => Limit,
        MidletError::Session(
            SessionError::Scheduler(e)
            | SessionError::Program(PackageProgramError::Program(ReferenceProgramError::Prepare(e))),
        ) if e.kind == PrepareErrorKind::AllocationFailed => Limit,
        MidletError::Session(_) | MidletError::Package(_) => InvalidInput,
        _ => InvalidState,
    }
}
