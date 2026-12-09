// SPDX-License-Identifier: GPL-3.0-only
use crate::package_open::truncate_chars;
use kilox::session::{MidletError, MidletRuntime};
use serde::{Deserialize, Serialize};

/// Structured summary of an uncaught guest fault or VM execution error.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultSummary {
    pub message: String,
    pub exception_class: Option<String>,
    pub exception_message: Option<String>,
    pub top_frame: Option<String>,
    pub stack_trace: Vec<String>,
}

/// Extracts structured fault details (exception class, message, and full stack
/// trace) alongside the formatted error string for automated failure grouping.
pub fn extract_fault_summary(
    phase: &str,
    err: &MidletError,
    runtime: &MidletRuntime,
) -> FaultSummary {
    let message = format_runtime_error(phase, err, runtime);
    let scheduler = runtime.session().scheduler();
    let mut exception_class = None;
    let mut exception_message = None;
    let mut top_frame = None;
    let mut stack_trace = Vec::new();

    if let Some(failure) = scheduler.failure() {
        if let (Some(owner), Some((name, desc))) = (
            scheduler.method_owner_name(failure.method_id),
            scheduler.method_signature(failure.method_id),
        ) {
            top_frame = Some(format!(
                "{}.{}{}@pc={}",
                String::from_utf8_lossy(owner),
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(desc),
                failure.pc
            ));
        }
        for tid in scheduler.thread_ids() {
            if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
                exception_class = Some(
                    scheduler
                        .object_class_name(ex)
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                        .or_else(|| scheduler.exception_class_name(ex).map(str::to_owned))
                        .unwrap_or_else(|| "<unknown>".to_owned()),
                );
                if let Some(detail) = runtime.inspect_object(ex.logical_id(), 0, 0) {
                    for field in &detail.fields {
                        if field.name == "detailMessage" || field.name == "message" {
                            if let kilox::execution::InspectedValue::ObjectRef {
                                object_id, ..
                            } = field.value
                            {
                                if let Some(str_obj) = runtime.inspect_object(object_id, 0, 0) {
                                    exception_message = str_obj.string_value;
                                }
                            }
                            break;
                        }
                    }
                }
                if let Some(trace) = scheduler.throwable_trace(ex) {
                    for frame in trace.iter().take(24) {
                        if let (Some(owner), Some((name, desc))) = (
                            scheduler.method_owner_name(frame.method_id()),
                            scheduler.method_signature(frame.method_id()),
                        ) {
                            stack_trace.push(format!(
                                "{}.{}{}@pc={}",
                                String::from_utf8_lossy(owner),
                                String::from_utf8_lossy(name),
                                String::from_utf8_lossy(desc),
                                frame.pc()
                            ));
                        }
                    }
                    if let Some(first) = stack_trace.first() {
                        top_frame = Some(first.clone());
                    }
                }
                break;
            }
        }
    }

    if exception_class.is_none() {
        if let Some(detail) = kilox::execution::last_runtime_error_detail() {
            let first = detail.lines().next().unwrap_or(&detail);
            exception_class = Some(truncate_chars(&format!("{err:?}: {first}"), 140));
        } else {
            exception_class = Some(truncate_chars(&format!("{err:?}"), 140));
        }
    }

    FaultSummary {
        message,
        exception_class,
        exception_message,
        top_frame,
        stack_trace,
    }
}

pub fn format_runtime_error(phase: &str, err: &MidletError, runtime: &MidletRuntime) -> String {
    let mut msg = format!("{phase}: {err:?}");
    if let Some(detail) = kilox::execution::last_runtime_error_detail() {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    let scheduler = runtime.session().scheduler();
    if let Some(failure) = scheduler.failure() {
        if let (Some(owner), Some((name, desc))) = (
            scheduler.method_owner_name(failure.method_id),
            scheduler.method_signature(failure.method_id),
        ) {
            msg.push_str(&format!(
                "\nMethod: {}.{}{}(pc={})",
                String::from_utf8_lossy(owner),
                String::from_utf8_lossy(name),
                String::from_utf8_lossy(desc),
                failure.pc
            ));
        }
        for tid in scheduler.thread_ids() {
            if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
                let class_name = scheduler
                    .object_class_name(ex)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .or_else(|| scheduler.exception_class_name(ex).map(str::to_string))
                    .unwrap_or_else(|| "<unknown>".to_string());
                let top = scheduler
                    .throwable_trace(ex)
                    .and_then(|t| t.first())
                    .and_then(|f| {
                        let owner = scheduler.method_owner_name(f.method_id())?;
                        let (name, desc) = scheduler.method_signature(f.method_id())?;
                        Some(format!(
                            "{}.{}{}@pc={}",
                            String::from_utf8_lossy(owner),
                            String::from_utf8_lossy(name),
                            String::from_utf8_lossy(desc),
                            f.pc()
                        ))
                    });
                let root = scheduler.thread_root_method(tid).and_then(|mid| {
                    let owner = scheduler.method_owner_name(mid)?;
                    let (name, desc) = scheduler.method_signature(mid)?;
                    Some(format!(
                        "{}.{}{}",
                        String::from_utf8_lossy(owner),
                        String::from_utf8_lossy(name),
                        String::from_utf8_lossy(desc),
                    ))
                });
                msg.push_str(&format!(
                    "\nUncaught(thread={tid}, root={}): {class_name} at {}",
                    root.as_deref().unwrap_or("?"),
                    top.as_deref().unwrap_or("?"),
                ));
            }
        }
    }
    msg
}
