# Documentation map

This index selects an **owning document** rather than introducing duplicate policy. Start with [`AGENTS.md`](../AGENTS.md), then read only the relevant contract.

| Question / task | Owning document |
| --- | --- |
| Purpose, non-goals, status, getting started | [`README.md`](../README.md) |
| Mission, requirements, staged commitment, work packages, risks and change control | [`project-plan.md`](project-plan.md) |
| Current baseline, open work, evidence pointers and next action | [`project-status.md`](project-status.md) |
| MIDP version differences, evidence limits and evolution experiments | [`profile-evolution.md`](profile-evolution.md) and [ADR-0005](adr/0005-legacy-midp-first-with-profile-aware-contexts.md) |
| First executable proof, supported bytecodes and rejection contract | [`wp02-execution-contract.md`](wp02-execution-contract.md) |
| Historical W14 v1 checkpoint rules and bounded core-state restore | [`wp03-checkpoint-contract.md`](wp03-checkpoint-contract.md) |
| Current local v2 synthetic host-request lifecycle, callback ownership, restore policy and G3H feasibility | [`wp04-host-feasibility-contract.md`](wp04-host-feasibility-contract.md) |
| WP05 virtual-thread scheduling, monitor, time, callback and checkpoint prerequisites | [`wp05-concurrency-contract.md`](wp05-concurrency-contract.md) |
| Local host-request process, ownership, hostile-input and measurement evidence | [`wp04-host-evidence.md`](wp04-host-evidence.md) |
| Local checkpoint observations, review, measurements and limits | [`wp03-checkpoint-evidence.md`](wp03-checkpoint-evidence.md) |
| Reference/exception prerequisites and source-only fixture research | [`wp02-reference-exception-research.md`](wp02-reference-exception-research.md) |
| VM/host ownership, execution model, snapshot semantics and open design questions | [`architecture.md`](architecture.md) |
| Milestones, evidence, stop criteria | [`validation-plan.md`](validation-plan.md) |
| Java ME / JVMS editions, source selection, clause-level traceability | [`specification-map.md`](specification-map.md) |
| GPLv3, clean-room provenance, third-party dependency review, release cautions | [`licensing-and-provenance.md`](licensing-and-provenance.md) |
| Test selection, guest fixture provenance, public CI and private compatibility corpus | [`testing.md`](testing.md) and [ADR-0003](adr/0003-public-fixtures-private-compatibility-corpus.md) |
| Commands, CI, reproducibility, pre-commit checklist | [`development.md`](development.md) |
| Consequential accepted decisions and alternatives | [`adr/`](adr/) |
| Multi-session assignments, isolated work, contract changes, review and integration | [`parallel-development.md`](parallel-development.md) |
| Code quality erosion, AI slop, simplification and evidence-based review | [`engineering-quality.md`](engineering-quality.md) |

Documents differentiate **requirements**, **accepted decisions**, **hypotheses**, and **observed evidence**. Experiments do not silently promote a proposal to a contract. Only claim capabilities demonstrated by tests at the relevant gate.

When resuming work, read project status and verify current remote refs before
selecting a package. The project plan is the development baseline proposal;
it does not supersede existing license, clean-room or specification contracts.
