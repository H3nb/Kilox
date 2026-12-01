// SPDX-License-Identifier: GPL-3.0-only
//! Isolated legacy checkpoint codec, version matrix, and state validators.

#[cfg(feature = "legacy-checkpoint")]
mod codec;
mod runtime_helpers;
#[cfg(feature = "legacy-checkpoint")]
mod validate;
#[cfg(feature = "legacy-checkpoint")]
mod versions;

#[cfg(feature = "legacy-checkpoint")]
pub(super) use codec::*;
pub(super) use runtime_helpers::*;
#[cfg(feature = "legacy-checkpoint")]
pub(super) use validate::*;
#[cfg(feature = "legacy-checkpoint")]
pub(crate) use versions::MAX_UI_CHECKPOINT_BYTES;
#[cfg(feature = "legacy-checkpoint")]
pub(super) use versions::*;

#[cfg(not(feature = "legacy-checkpoint"))]
pub(crate) const MAX_UI_CHECKPOINT_BYTES: usize = 0;
