// SPDX-License-Identifier: GPL-3.0-only
//! Collection at VM-owned instruction boundaries; no host handles are roots.

#[allow(unused_imports)]
use super::*;

pub use mark::Marker;

#[path = "gc/budget.rs"]
mod budget;
#[path = "gc/mark.rs"]
mod mark;

pub use budget::AllocationNeed;
pub use budget::{
    allocation_need, array_bytes, array_under_pressure, incomplete_cleanup, under_pressure,
};
#[allow(unused_imports)]
pub use mark::{CollectionPlan, GcScratch};
