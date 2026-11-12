# Kilox — development handoff

**Dated handoff record (2026-11-12).** This preserves the original workspace transfer and WIP warnings; it is not the live status page. See [project status](docs/project-status.md) for the integrated private baseline. The project and Rust crate are now **Kilox**; historical URLs, snapshot signatures and guest fixture identities are retained for compatibility and provenance.

Development was paused at the maintainer's request on 2026-11-12. This private
repository preserves the integrated implementation, unfinished work and local
branch history. It is a handoff backup, not a release or a conformance claim.
Read AGENTS.md and the documentation map before resuming.

## Start here

The integrated, tested code baseline is `fc0c7d1627137ee11aeb9757ddda18d43ebcc49d`
on `codex/wp05-independent-callbacks`. The backup repository's `main` adds this
handoff to that baseline. The full baseline passed 442 tests across 57 targets,
formatting and strict all-target Clippy on stable Rust 1.99.1 / Windows MSVC.
The Unifont converter check and native text preview also passed. There is no
public runtime CI or general CLDC/MIDP acceptance claim.

The latest unfinished CLDC work is on `codex/guest-byte-array-output`, checkpoint
`895bdf56405388baa490b2212554afe11d7583e2`. Do not treat it as accepted or merge it
without review and checks. It includes fixtures and integration-test drafts,
ordinary Instance-backed ByteArrayOutputStream fields, protected access checks,
virtual OutputStream write loops, native buffer operations, GC and codec work.

At that checkpoint, initial cargo check and four focused internal byte_io tests
passed. Guest integration/fresh-process tests, strict Clippy and the full suite
were not run on the final checkpoint. The branch's new coverage/docs describe
intended WIP and must be verified against actual runtime behavior.

## Working on another computer and returning

The maintainer intends to continue on another computer, then return to the
original workspace after quota reset. GitHub is the source of the handoff;
changes made on another computer must be committed and pushed here, not left
only in a chat, local worktree, ignored target directory or filesystem patch.

Clone this private repository and read this file. Normal builds use the
committed original fixtures and bundled font inputs; the original laptop's
private SDK/docs/sample folders are not required. On a fresh machine with Rust
installed, use cargo commands without --offline so the locked reviewed crates
can be fetched. Java/ECJ is needed only for deliberate fixture regeneration,
not the standard Rust test suite. Follow docs/development.md for toolchain use.

Preserve unfinished work on its named branch. Publish tested integrations and
an updated handoff to this private repository; keep public-upstream restrictions
intact. State the tested SHA and remaining WIP honestly.

Before resuming in the original chat/workspace, fetch this repository's latest
main and work branches, inspect divergence and local status, then reconcile
against the latest remote work without overwriting unrelated changes. Do not
resume from the older local checkpoint or force-push over the other agent.
This handoff does not resume the paused development goal by itself.

## Immediate unresolved BAOS work

- Reproduce a review finding: an admitted helper parameter/return signature can
  enable byte_io capability without registering BAOS's two intrinsic fields.
  A forged complete BAOS record may then match an empty instance layout during
  restore. Ensure source-derived capability, intrinsic layout registration,
  field budget and hostile-state rejection agree before accepting this work.
  This was identified by source review; a runtime reproducer is still needed.
- Check direct IO Fieldref registration before resolution and confirm protected
  access negatives fail for the intended caller/receiver rule, not an earlier
  unsupported constructor or opcode.
- Run the guest proof entries and fresh-process drafts. Preserve virtual
  dispatch, source mutation during default per-byte writes, partial guest
  failure effects, retained array aliases and atomic native growth/copy.
- Typed subclass-written buf/count states must remain checkpointable, including
  null buffers or negative counts. size reads raw count and reset writes zero;
  storage checks apply when an operation actually needs a buffer. Do not invent
  a Java exception for undefined/inconsistent storage state.

The closed-bundle IO model deliberately uses two fixed defining contexts:
application classes share one context, distinct from VM library definitions.
Equal package spelling does not confer bootstrap package privilege. This is
not a ClassLoader API or general-loading implementation. Total field cap stays
64 including the required platform fields. Native/synthetic method allowances
and both checkpoint validators must agree. No hidden duplicate stream state,
OS streams, close/charset policy or unreviewed descriptor expansion is intended.

## Integrated capabilities and next graphics work

The integrated branch contains the bounded core/scheduler/session/lifecycle
experiments, stable scoped host handles, pause/rate control, explicit-ID GC,
char arrays, canonical UTF-16 Strings, immutable PNG byte-array Image creation,
Canvas/display and CPU graphics. Original cross-process regressions combine
String, PNG, Canvas input/repaint, pause and 250% virtual-time scaling. These are
bounded executable subsets, not a complete CLDC verifier, runtime, suite manager
or game compatibility claim. General class initialization, additional primitive
and reference types, broad libraries and high-level LCDUI remain unfinished.

The explicit host bitmap text backend is integrated; javax Font and guest text
calls are not. Pinned GNU Unifont sources, notices and the offline converter are
under assets/fonts and tools. Third-party font licenses/options are retained
separately from original GPL-3.0-only code. Glyph coverage is not shaping/bidi.

Next graphics readiness remains unimplemented: Font identity/descriptors,
Graphics current/default font, restore and font-resource revision binding,
member-specific C/Z adapters and range exceptions. StringIndexOutOfBoundsException
is needed by substringWidth/drawSubstring and is not yet implemented. The idea
of mapping valid face/style/size requests to an actual SYSTEM/PLAIN/MEDIUM font
was research only, not an accepted policy; do not fabricate unavailable styles.

## Branches, inputs and validation

[The branch inventory](docs/handoff-branches.tsv) records all local heads before
this handoff commit; GitHub branch refs are authoritative after upload. Draft
branches and earlier experiments are preserved for recovery, not acceptance.
Extra source-only checkpoints preserve old array and BAOS fixture drafts and a
checkpoint-contract edit; do not blindly merge those historical branches.

Private MIDlets, SDK/compiler binaries, specification archives, credentials,
ignored target directories and machine-local audit logs are not included.
Committed guest fixtures are original and carry recipes/hashes. Public tests
consume them without proprietary tools. Retained font inputs rebuild offline.

Usual validation:

```sh
cargo fmt --all -- --check
cargo clippy --offline --locked --all-targets -j 1 -- -D warnings
cargo test --offline --locked -j 1
python tools/convert_unifont.py --check
```

Offline Cargo requires the reviewed locked dependencies already cached. Serialize
heavy Cargo/rustc/link jobs across worktrees: concurrent MSVC builds previously
exhausted available paging memory. Do not change machine settings as a workaround.

## Publication boundary

The public upstream remains https://github.com/H3nb/J2ME-VM. Its main was last
verified at `8b14b826dae5a45c01778d3e89677f6204d3253c`. This private backup does
not change that branch. Issue #30 still tracks unresolved specification-use and
publication basis; clean-room authorship, GPL or green tests do not clear it.
Keep runtime work private until the applicable gate is resolved. Preserve the
no-unsafe, original-code, provenance and no-private-corpus rules in AGENTS.md.
GitHub Actions were disabled at the time of this handoff. They have since been enabled; consult current workflow results instead of using this historical note as CI status.
