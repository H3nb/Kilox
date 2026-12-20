// SPDX-License-Identifier: GPL-3.0-only
use crate::package_open::truncate_chars;
use kilox::session::{MidletOperation, MidletRuntime};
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

fn format_frame(
    scheduler: &kilox::execution::SchedulerMachine,
    method: usize,
    pc: usize,
) -> String {
    let owner = scheduler.method_owner_name(method).unwrap_or(b"?");
    let (name, desc) = scheduler.method_signature(method).unwrap_or((b"?", b""));
    format!(
        "{}.{}{}@pc={pc}",
        String::from_utf8_lossy(owner),
        String::from_utf8_lossy(name),
        String::from_utf8_lossy(desc)
    )
}

pub(crate) fn lifecycle_fault(runtime: &MidletRuntime) -> Option<FaultSummary> {
    let cause = runtime.lifecycle_exception()?;
    let phase = match cause.operation {
        MidletOperation::Construct => "constructor",
        MidletOperation::Start => "startApp()",
        MidletOperation::Pause => "pauseApp()",
        MidletOperation::Destroy { .. } => "destroyApp()",
        _ => "lifecycle callback",
    };
    let scheduler = runtime.session().scheduler();
    let stack_trace: Vec<_> = cause
        .frames
        .iter()
        .map(|frame| format_frame(scheduler, frame.method_id(), frame.pc()))
        .collect();
    let class = cause.exception_class.as_deref().unwrap_or("<unknown>");
    let detail = cause
        .exception_message
        .as_deref()
        .filter(|msg| !msg.is_empty());
    let message = match detail {
        Some(detail) => format!("MIDlet {phase} failed: {class}: {detail}"),
        None => format!("MIDlet {phase} failed: {class}"),
    };
    Some(FaultSummary {
        message,
        exception_class: cause.exception_class.clone(),
        exception_message: cause.exception_message.clone(),
        top_frame: stack_trace.first().cloned(),
        stack_trace,
    })
}

/// Extracts structured fault details (exception class, message, and full stack
/// trace) alongside the formatted error string for automated failure grouping.
pub fn extract_fault_summary(
    phase: &str,
    err: &impl std::fmt::Debug,
    runtime: &MidletRuntime,
) -> FaultSummary {
    if let Some(fault) = lifecycle_fault(runtime) {
        return fault;
    }
    let message = format_runtime_error(phase, err, runtime);
    let scheduler = runtime.session().scheduler();
    let mut exception_class = None;
    let mut exception_message = None;
    let mut top_frame = None;
    let mut stack_trace = Vec::new();

    if let Some(failure) = scheduler.failure() {
        top_frame = Some(format_frame(scheduler, failure.method_id, failure.pc));
        let tid = failure.thread_id;
        if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
            exception_class = Some(
                scheduler
                    .object_class_name(ex)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .or_else(|| scheduler.exception_class_name(ex).map(str::to_owned))
                    .unwrap_or_else(|| "<unknown>".to_owned()),
            );
            exception_message = scheduler.throwable_message_string(ex);
            if exception_message.is_none() {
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
            }
            if let Some(trace) = scheduler.throwable_trace(ex) {
                stack_trace.extend(
                    trace
                        .iter()
                        .rev()
                        .take(24)
                        .map(|frame| format_frame(scheduler, frame.method_id(), frame.pc())),
                );
                if let Some(first) = stack_trace.first() {
                    top_frame = Some(first.clone());
                }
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

pub fn format_runtime_error(
    phase: &str,
    err: &impl std::fmt::Debug,
    runtime: &MidletRuntime,
) -> String {
    if let Some(fault) = lifecycle_fault(runtime) {
        return fault.message;
    }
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
        let tid = failure.thread_id;
        if let Some(ex) = scheduler.thread_uncaught_exception(tid) {
            let class_name = scheduler
                .object_class_name(ex)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .or_else(|| scheduler.exception_class_name(ex).map(str::to_string))
                .unwrap_or_else(|| "<unknown>".to_string());
            let detail = scheduler.throwable_message_string(ex);
            let detail = detail.as_deref().filter(|msg| !msg.is_empty());
            let top = scheduler
                .throwable_trace(ex)
                .and_then(|t| t.last())
                .map(|f| format_frame(scheduler, f.method_id(), f.pc()));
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
            match detail {
                Some(detail) => msg.push_str(&format!(
                    "\nUncaught(thread={tid}, root={}): {class_name}: {detail} at {}",
                    root.as_deref().unwrap_or("?"),
                    top.as_deref().unwrap_or("?"),
                )),
                None => msg.push_str(&format!(
                    "\nUncaught(thread={tid}, root={}): {class_name} at {}",
                    root.as_deref().unwrap_or("?"),
                    top.as_deref().unwrap_or("?"),
                )),
            }
        }
    }
    msg
}
