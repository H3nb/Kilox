// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room static API coverage matrix (`kilox-desktop audit <jar-or-dir>`).

mod scanner;

#[allow(unused_imports)]
pub use scanner::{
    audit_usage, parse_audit_config, run_audit, run_audit_cli, ApiUsageRow, AuditConfig,
    CoverageMatrixReport, JarAuditEntry, JarCoverageStatus, MissingClassRow, MissingPackageRow,
};
