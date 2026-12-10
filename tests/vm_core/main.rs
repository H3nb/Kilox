// SPDX-License-Identifier: GPL-3.0-only

mod admission_bounds_tests;
mod arithmetic_tests;
mod arraycopy_tests;
mod bitwise_tests;
mod boolean_callback_tests;
mod callback_argument_tests;
mod callback_sequence_tests;
mod char_array_tests;
mod checked_exception_tests;
mod class_bundle_tests;
mod class_initialization_tests;
mod classfile_tests;
mod constructor_argument_tests;
mod constructor_unwind_tests;
mod current_thread_guest;
mod double_execution_tests;
mod empty_dispatch_tests;
mod execution_calls_tests;
mod execution_exceptions_tests;
mod execution_host_tests;
mod execution_tests;
mod float_execution_tests;
mod garbage_collection_tests;
mod guest_exception_tests;
mod heap_inspect_tests;
mod integral_backend_tests;
mod java_thread_tests;
mod long_value_tests;
mod monitor_tests;
mod monitor_unwind_tests;
mod number_format_exception_constructor_tests;
mod object_array_tests;
mod package_method_access_tests;
mod primitive_array_tests;
mod protected_constructor_tests;
mod protected_invocation_tests;
mod reference_type_tests;
mod reflective_construction_tests;
mod scheduler_tests;
mod stack_operation_tests;
mod switch_tests;
mod synchronized_methods_guest;
mod thread_priority_tests;
mod throwable_print_stack_trace_guest;
mod trace_diagnostics_tests;
mod typed_reference_array_tests;
mod weak_reference_tests;
mod wide_local_tests;

fn midp_fixture_bundles() -> [kilox::execution::ClasslibBundle; 2] {
    [
        kilox::execution::ClasslibBundle::Cldc,
        kilox::midp_profile_bundle(),
    ]
}
