# Kilox documentation map and authority

Start with [the project README](../README.md) for an overview, [AGENTS.md](../AGENTS.md) before modifying code, and [project status](project-status.md) for the integrated private baseline. Read **only** relevant source/tests and documents; do not load the entire research archive for every change.

**Scope:** this private handoff repository includes bounded runtime experiments integrated after the older public-upstream checkpoint. The status page distinguishes both histories; past contracts and evidence are preserved for provenance.

| Need | Owning source |
| --- | --- |
| Project mission, actual features and basic build | [Root README](../README.md) |
| Private integrated capabilities, older public research and current blockers | [Project status](project-status.md); verify against live GitHub |
| Requirements, work packages, dependency order and scope changes | [Project plan](project-plan.md) |
| Accepted VM/host boundaries and architecture hypotheses | [Architecture](architecture.md) and accepted [ADRs](adr/) |
| Version-specific Java ME/JVMS source evidence and unresolved gaps | [Specification map](specification-map.md) |
| License, clean-room boundaries, permitted source use | [Licensing and provenance](licensing-and-provenance.md) |
| Tests, original fixtures, public/private corpus rules | [Testing](testing.md) |
| Build, CI, PR and integration checks | [Development](development.md) |
| Risk-proportional implementation/review quality | [Engineering quality](engineering-quality.md) |
| Autonomous task continuity and optional multi-agent assignments | [Parallel development](parallel-development.md) |
| Experiment gates and acceptance conditions | [Validation plan](validation-plan.md) |
| MIDP-version differences and future evolution | [Profile evolution](profile-evolution.md); [ADR-0005](adr/0005-legacy-midp-first-with-profile-aware-contexts.md) |

## Feature-specific contracts and research

| Scope | Evidence / document | Authority |
| --- | --- | --- |
| Existing bounded execution, typed values and closed class bundles | [WP02 execution contract](wp02-execution-contract.md) | Actual **partial** implementation contract; compare with source |
| CLDC library type inventory, member gaps and UTF-16/String support | [Library coverage](cldc-library-coverage.md) | Version-labelled API evidence and bounded private guest/backend bindings; full CLDC remains open |
| Method lookup optimization | [WP02 evidence](wp02-method-lookup-evidence.md) | Experiment-specific evidence |
| Reference/exception prerequisites | [WP02 reference/exception research](wp02-reference-exception-research.md) | Historical research evidence; compare with the integrated private reference/exception subset |
| Virtual concurrency, monitors, closed-bundle scheduler and restore | [WP05 concurrency contract](wp05-concurrency-contract.md) | Bounded scheduler integrated here; no general Java Thread API or accepted G4 gate |
| Single-MIDlet lifecycle, notifications and restore | [Local lifecycle controller](wp05-concurrency-contract.md#local-midlet-lifecycle-controller) | Bounded integration here; full suite management remains open |
| Local core checkpoint experiment | [Contract](wp03-checkpoint-contract.md), [evidence](wp03-checkpoint-evidence.md) | Bounded versioned recovery integrated here; not general save states |
| Local host request and v2 checkpoint experiment | [Contract](wp04-host-feasibility-contract.md), [evidence](wp04-host-evidence.md) | Bounded host-event recovery integrated here |
| CPU graphics and render/presentation boundaries | [Graphics and LCDUI contract](graphics-lcdui-contract.md) | CPU backend and bounded Canvas/display bindings integrated here; full LCDUI remains open |
| Fixture provenance and bounded tests | [Fixture README](../tests/fixtures/README.md) and related fixture notes | Test evidence, not Java certification |

**Authority distinction:** a requirement says what is needed; an ADR records an accepted consequential decision; a proposal describes a possible design; a successful experiment provides bounded evidence; only integrated implementation plus relevant verification supports a capability claim. Do not infer that all proposals are approved simply because they are in `docs/`.

Keep existing paths stable for historical links. When consolidating, edit the owning document rather than duplicating rules or creating new workflow registries. GitHub Issues, PRs, commits and CI already own task history.
