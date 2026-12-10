// SPDX-License-Identifier: GPL-3.0-only
//! MMAPI terminal playback errors and asynchronous InputStream cleanup.

use super::events::Kind;
use super::{get, player_mut, Call, MediaClip, Phase, INPUT};
#[allow(unused_imports)]
use crate::profile::extensions::*;
use crate::profile::vm::MidpClass;
use crate::profile::vm::{
    heap_object, select_class_implementation, BundleMethodQueue, ExecutionError, HostObjectHandle,
    ObjectId, PrepareError, SchedulerActivationError, SchedulerMachine, Value, MAX_THREADS,
};
use kilox_vm::execution::cldc::byte_io;

const CLOSE: (&[u8], &[u8]) = (b"close", b"()V");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceCleanup {
    pub(crate) source: ObjectId,
    pub(crate) context: Option<u64>,
}

pub(crate) fn prepare_stream_cleanup(
    queue: &mut BundleMethodQueue<'_, '_>,
) -> Result<(), PrepareError> {
    let (name, descriptor) = Call::CreateStream.signature();
    if queue
        .environment
        .class(queue.environment.midp_id(MidpClass::MediaManager))
        .is_some_and(|class| {
            class.methods.iter().any(|method| {
                method.name == name
                    && method.descriptor == descriptor
                    && method.program_method.is_some()
            })
        })
    {
        // Prepare virtual close targets even when no guest code calls Player.close().
        byte_io::virtual_site(queue, INPUT, CLOSE.0, CLOSE.1, 0)?;
    }
    Ok(())
}

pub trait AudioPlaybackFailureExt {
    fn report_audio_playback_failure(
        &mut self,
        handle: HostObjectHandle,
    ) -> Result<bool, ExecutionError>;
}

impl AudioPlaybackFailureExt for SchedulerMachine {
    fn report_audio_playback_failure(
        &mut self,
        handle: HostObjectHandle,
    ) -> Result<bool, ExecutionError> {
        let Some(id) = self.engine.resolve_host_handle(handle) else {
            return Ok(false);
        };
        let Some(player) = self.engine.profile_player_mut(id) else {
            return Ok(false);
        };
        if !matches!(player.phase, Phase::Started | Phase::Prefetched)
            || !matches!(player.clip, Some(MediaClip::Mp3(_) | MediaClip::Aac(_)))
        {
            return Ok(false);
        }
        if let Some(source) = player.close_with_event(Kind::Error)? {
            player.events.source_cleanup = Some(SourceCleanup {
                source,
                context: None,
            });
        }
        Ok(true)
    }
}

pub(crate) trait MediaCleanupExt {
    fn pump_failed_source_cleanup(&mut self) -> Result<(), ExecutionError>;
}

impl MediaCleanupExt for SchedulerMachine {
    fn pump_failed_source_cleanup(&mut self) -> Result<(), ExecutionError> {
        while let Some((player, context)) =
            self.engine.profile.player_objects().iter().find_map(|&id| {
                let cleanup = get(&self.engine.objects, self.engine.profile.arena(), id)?
                    .events
                    .source_cleanup?;
                let context = cleanup.context?;
                self.context(context)?.terminal?;
                Some((id, context))
            })
        {
            self.retire_callback(context)
                .map_err(|_| ExecutionError::InvalidHeapState)?;
            player_mut(
                &self.engine.objects,
                self.engine.profile.arena_mut()?,
                player,
            )?
            .events
            .source_cleanup = None;
        }
        if self.contexts.len() >= MAX_THREADS {
            return Ok(());
        }
        let Some((player, source)) = self.engine.profile.player_objects().iter().find_map(|&id| {
            let cleanup = get(&self.engine.objects, self.engine.profile.arena(), id)?
                .events
                .source_cleanup?;
            cleanup.context.is_none().then_some((id, cleanup.source))
        }) else {
            return Ok(());
        };
        let environment = &self.engine.program.class_environment;
        let class = heap_object(&self.engine.objects, source)
            .ok_or(ExecutionError::InvalidHeapState)?
            .class;
        let method = select_class_implementation(environment, class, CLOSE.0, CLOSE.1)
            .and_then(|(owner, index)| environment.class(owner)?.methods.get(index)?.program_method)
            .ok_or(ExecutionError::InvalidHeapState)?;
        let context = match self.prepare_activation(method, Some(Value::Object(source)), &[]) {
            Ok(context) => context,
            Err(SchedulerActivationError::FrameLimit) => return Ok(()),
            Err(SchedulerActivationError::AllocationFailed) => {
                return Err(ExecutionError::AllocationFailed)
            }
            Err(SchedulerActivationError::IdExhausted) => {
                return Err(ExecutionError::SchedulerContextIdExhausted)
            }
            Err(_) => return Err(ExecutionError::InvalidHeapState),
        };
        self.contexts
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        self.ready
            .try_reserve(1)
            .map_err(|_| ExecutionError::AllocationFailed)?;
        let id = context.id;
        self.contexts.push(context);
        player_mut(
            &self.engine.objects,
            self.engine.profile.arena_mut()?,
            player,
        )?
        .events
        .source_cleanup = Some(SourceCleanup {
            source,
            context: Some(id),
        });
        self.enqueue_activation(id);
        Ok(())
    }
}
