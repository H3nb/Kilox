// SPDX-License-Identifier: GPL-3.0-only
//! Collection at VM-owned instruction boundaries; no host handles are roots.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
use mark::Marker;

mod budget;
mod mark;

pub use budget::AllocationNeed;
pub(in crate::execution) use budget::{
    allocation_need, array_bytes, array_under_pressure, incomplete_cleanup, under_pressure,
};
#[allow(unused_imports)]
pub(in crate::execution) use mark::CollectionPlan;

#[cfg(test)]
mod tests;
