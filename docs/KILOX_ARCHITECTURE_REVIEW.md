# Kilox Architecture Review

[Architecture](architecture.md) describes the current system. [AGENTS.md](../AGENTS.md) governs changes. This review records the evidence and criteria for separating the CLDC engine from its profiles. The [AI execution plan](KILOX_AI_EXECUTION_PLAN.md) sequences the work, and the [audit execution plan](AUDIT_EXECUTION_PLAN.md) tracks acceptance and closure.

## Profile boundary

The [workspace manifest](../Cargo.toml) defines 13 crates. The split between [kilox-vm](../crates/kilox-vm/Cargo.toml) and [kilox-midp](../crates/kilox-midp/Cargo.toml) already separates the VM from MIDlet session orchestration, and media decoders live in [kilox-audio](../crates/kilox-audio/Cargo.toml). The VM still contains [LCDUI bindings](../crates/kilox-vm/src/execution/midp_ui/lcdui.rs), [RMS store bindings](../crates/kilox-vm/src/execution/midp_net_rms/rms_binding.rs), [HTTP bindings](../crates/kilox-vm/src/execution/midp_net_rms/http_connection.rs), and [profile-specific native hooks](../crates/kilox-vm/src/execution/natives.rs). Those dependencies identify the remaining work needed to reach a pure CLDC core.

- Keep class admission, bytecode execution, heap and monitors in the CLDC core. Move profile-specific behavior when its guest API, exceptions, state ownership, and checkpoint implications are understood and verified.
- Use MIDP as the first pluggable profile. Add DoJa and WIPI-Java after the MIDP boundary is proven. The baseline is CLDC 1.0/1.1. CLDC 8 and native WIPI-C are outside its scope.
- Keep operating-system resources at the host boundary. Verify each new profile independently against the core while rerunning the affected MIDP fixtures.
