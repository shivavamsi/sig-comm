<!--
Sync Impact Report
- Version change: 1.5.0 → 2.0.0 (MAJOR: part of Principle V redefined incompatibly)
- Reason: the project owner agreed on one service account, for the daemon, with apps running under their
  own login. A later draft gave each app its own OS user without saying so. Restored on 2026-12-23
- Modified principles: V. Least Privilege and Private by Default (same title)
- Added sections: none
- Removed sections: none
- Templates and specs:
  ✅ docs/requirements.md (section 3, IPC-2, CLI-1, section 6 and the acceptance table)
  ✅ specs 006, 014, 019 and 020
  ✅ plan, spec and tasks templates reviewed, no change needed
- Deferred TODOs: none
-->

# sig-comm Constitution

sig-comm carries Signal messages between local apps and explicitly trusted contacts and groups.
**sig-comm decides who may talk. The app decides what a message may do.**

MUST and MUST NOT are binding. IDs such as TR-1 refer to the
[requirements baseline](../../docs/requirements.md), which holds the detailed behavior and
numbers.

## Core Principles

### I. Security First, Default Deny

- When security conflicts with resource use, convenience or schedule, security MUST win.
- Text from anyone except an authorized sender in an authorized chat MUST NOT reach an app. App content
  MUST NOT go to any destination that is not authorized (TR-1).
- Authorization MUST use authenticated Signal account and group IDs. It MUST NOT use names, phone
  numbers, aliases or message text (TR-2).
- Authorization MUST be rechecked before every app delivery, network submission and retry (TR-6).
- Missing, stale or ambiguous authorization state MUST fail closed.
- The daemon MUST NOT send replies, receipts, typing indicators or recovery messages to untrusted
  senders (TR-8).
- The daemon MUST NOT interpret or execute message text. Commands, permissions and approvals belong
  to the app.

**Rationale**: Anyone can message the account, and connected apps may be able to act on the owner's
computer. A single missed check exposes both.

### II. Official Signal Components Only

- Signal integration MUST use libsignal and Signal's published protocol definitions, pinned to exact
  revisions.
- Third-party Signal clients, wrappers and libraries MUST NOT be used, including as dependencies,
  test tools or sources of copied code. Automating Signal Desktop or reading its database is also
  prohibited.
- All Signal cryptography MUST come from libsignal. Custom cryptographic implementations are
  prohibited (SP-5).
- Documentation MUST describe sig-comm as an unofficial client and MUST NOT imply Signal's endorsement
  or support.

**Rationale**: Fewer parties to trust with the account's keys. Signal does not support outside use of
libsignal, so exact pins make upstream changes deliberate and testable.

### III. Safe, Bounded Rust

- Every project crate MUST set `#![forbid(unsafe_code)]`. Platform calls MUST go through vetted crates
  that expose safe APIs.
- Input crossing a trust boundary MUST be parsed once at the edge into types that cannot hold invalid
  values. Signal traffic, IPC frames, configuration, stored state and terminal input all qualify.
- Outside input MUST NOT be able to cause a panic. Arithmetic on values derived from input MUST be
  checked, and release builds MUST enable overflow checks.
- Every queue, buffer, collection, frame, connection count, retry and external wait MUST have a limit,
  and each limit MUST have a defined behavior when reached.
- Locks MUST NOT be held across `.await`. Every operation that changes state MUST remain correct if
  cancelled at any await point.

**Rationale**: Rust prevents memory errors in safe code. It does not prevent denial of service, unbounded
growth, lost work or logic errors.

### IV. Commit Before Acknowledging, Never Guess

- State MUST be durably committed before the daemon acknowledges Signal or accepts an app's request
  (SP-2, OUT-3).
- Protocol state and the queue change it belongs to MUST commit in one transaction.
- An uncertain send MUST be reported as `unknown` and MUST NOT be retried automatically (OUT-5).
- Accepted work MUST NOT be silently dropped. Every discard, expiry and failure MUST leave a recorded
  outcome or counter.
- Unreadable state MUST NOT be overwritten or reinitialized. The daemon stays running, stops messaging
  and reports the reason (RS-6).
- Queued work MUST NOT move to a different account, contact, group audience or app (AC-2, TR-6).

**Rationale**: The process will be killed, the Mac will sleep and the network will drop. An honest
"unknown" is safer than a duplicate message or a false success.

### V. Least Privilege and Private by Default

- The daemon MUST run as its own non-interactive service account. An app MAY run under a person's login,
  an administrator's included, and several apps MAY share one account (IPC-2). Anything running under an
  app's account can act as that app.
- Trust, routing and account changes MUST require administrator rights through a separate local control
  path. No app-facing method may reach them.
- There MUST be no remote management, telemetry or network service other than Signal.
- Logs, errors and debug output MUST NOT contain message text, contact or group identifiers, keys,
  credentials, QR material or raw frames (NF-7).
- Message content MUST be deleted once acknowledged, discarded or finished. Data files MUST be private
  to the service account.
- Untrusted text MUST be escaped before it reaches a terminal (CLI-3).

**Rationale**: OS permissions apply to users, not programs. The daemon's own account keeps the Signal keys
and the trust list from any program without administrator rights. Apps that share an account are not kept
apart.

### VI. Test First, Prove Failure Behavior

- Every behavior change MUST start with a test that is seen to fail for the expected reason. Every
  fixed bug MUST gain a regression test.
- Tests are required for every feature. This is a standing, explicit request to any tool that
  generates tests only when asked.
- Each security rule MUST have a test of the refusal. Each limit MUST be tested at the limit and just
  beyond it.
- Each durable commit MUST be tested with a crash on both sides of it (SP-2).
- Parsers of untrusted bytes MUST have property tests or fuzz targets.
- CI tests MUST be deterministic, with a fake transport and controllable time, and MUST NOT need a
  live Signal account.
- Passing simulated tests MUST NOT be reported as proof of interoperability. That requires a recorded
  test against an official Signal app.
- Reports MUST state what ran, what failed and what was skipped. A skipped check is not a pass.

**Rationale**: The protocol handling around libsignal is our own code, and its likely faults appear only
during crashes, races and hostile input.

### VII. Lightweight and Minimal

- Use the smallest amount of code that meets a current requirement. Speculative features, options and
  abstractions MUST NOT be added.
- The daemon MUST be one long-running process with no external runtime service other than Signal.
- Each new direct dependency MUST have a recorded reason and vetting. The standard library or an
  existing dependency MUST be preferred when it does the job.
- The daemon MUST be event driven, with no busy polling, and MUST meet the measured memory, CPU,
  latency and disk budgets (NF-1, NF-2, NF-3, NF-8).
- A missed budget MUST be reported. Changing it requires the project owner's approval and an updated
  requirement.

**Rationale**: Less code and fewer dependencies mean less to attack, audit and keep running all day.

### VIII. Code That Reads Like Prose

- Names MUST state intent in full words. Abbreviations are allowed only for established domain terms such
  as ACI, UID and IPC. Rust's standard naming conventions apply.
- Each function MUST do one thing at one level of detail, so that a caller reads as a sequence of
  plainly named steps.
- Code MUST be understandable without comments. A comment is allowed only for a reason the code cannot
  express, such as an outside constraint, a protocol quirk or a security decision. It MUST say why,
  never what.
- Commented-out code and leftover TODO notes MUST NOT remain.
- Dependencies MUST point inward. Domain rules MUST NOT perform I/O or depend on Signal, storage, IPC, the
  terminal or the operating system. Those are adapters around the domain.
- Published interfaces MUST be documented in contract documents. Lint rules that demand documentation
  comments MUST be turned off in the shared lint configuration, with the reason recorded there.

**Rationale**: Security-critical code is read far more often than it is written. Clear names cannot drift
out of date the way comments do.

### IX. Clear Scope Before Code

- Coding MUST NOT start while a requirement is ambiguous, contradictory or missing acceptance criteria.
  The open question MUST go to the project owner, and work on that requirement waits for the answer.
- An assumption that affects behavior, security or stored data MUST be confirmed by the project owner
  before coding. Recording it is not enough.
- A spec MUST be split when it spans more than one milestone, bundles capabilities that can be delivered
  separately, or is too large to review in one sitting.
- The proposed split MUST be approved by the project owner before the specs are written. Each resulting
  spec MUST have its own outcome, acceptance criteria and place in the order of dependencies.

**Rationale**: A wrong guess in this system can expose private messages. Small, clear specs surface
those questions while they are cheap to answer.

### X. The Project Owner Controls Git

- Agents MUST NOT run git commands, including read-only ones. The one exception is below.
- Agents MUST NOT create branches, commits, tags, pushes, merges or pull requests by any other route, such
  as scripts, IDE tools or hosting APIs.
- When a skill, script or template calls for git, the agent MUST skip that step, say so and ask the project
  owner for anything it needs.
- Agents MUST list the files they changed and MAY suggest a commit message.
- **Exception for `boring-sys`**: the build script of Signal's `boring-sys` MAY run git, and agents MAY
  run the Cargo builds that start it. Today that build uses git to patch its own copy of BoringSSL in the
  build folder, and BoringSSL's CMake files ask git for a version. Agents MUST NOT call git themselves.
  Before running a build in which any other package calls git, an agent MUST ask the project owner.
- Some tools run git on their own, and agents MUST run them offline. For the checks that is
  `bash scripts/check.sh --offline`, because online `cargo deny` updates its database with git. To fetch new
  advisories, agents MAY run `GIT_CONFIG_NOSYSTEM=1 cargo audit`. The project owner and CI run the checks
  online.

**Rationale**: The project owner decides what enters the history and when. Signal's build of BoringSSL
needs git on a private copy, which leaves the project's history alone.

## Technical and Operational Constraints

- **Platforms**: macOS ships first. Linux MUST build and pass network-free tests in CI from M1. Windows
  is deferred. OS-specific code MUST stay in one `platform` module (PF-1, PF-2).
- **Toolchain**: Stable Rust, edition 2024, with a pinned toolchain and declared `rust-version`.
  Production builds MUST NOT need nightly.
- **Dependencies**: `Cargo.lock` MUST be kept in version control and CI MUST build with `--locked`. Git dependencies
  MUST come from an allowed host and be pinned by commit. Lockfile changes MUST be reviewed.
- **Interfaces**: Signal integration MUST sit behind one small trait so tests can replace it. The local
  IPC protocol MUST be versioned, reject unknown methods and fields, and have published contract tests.
- **Service**: The daemon MUST start at boot, restart after a crash and recover its queues without manual
  action, within the operating system's disk-unlock limits (section 5 of the baseline).
- **Upgrades**: An upgrade MUST have a safe rollback path and MUST NOT restore stale protocol state after
  new traffic has been processed (RS-8).
- **Upstream**: libsignal and the message schema MUST be reviewed for updates monthly.
- **Licensing**: AGPL obligations from libsignal and the message schema MUST be reviewed before any
  distribution.
- **Intended use**: Personal automation in trusted chats. Bulk messaging, broadcasts and recipient lists
  MUST NOT be built.

## Development Workflow and Quality Gates

Every task MUST use the relevant installed skills. Check for them before starting. Rust work MUST follow
the `rust-engineer` skill. Where a skill differs from this constitution or the baseline, the skill yields.

### Delivery Stages

1. **Specify**: Scope MUST be checked against Principle IX first. Each spec MUST cite the requirement IDs it
   covers and state its trust boundaries, denied cases, limits and failure behavior. Each spec MUST have
   one branch named `feature/NNN-short-name`, matching its folder `specs/NNN-short-name`. For example,
   `specs/001-link-account` uses `feature/001-link-account`. The agent states the name and the project owner
   creates the branch.
2. **Plan**: Each plan MUST pass the Constitution Check before research and again after design. A change to
   a trust boundary MUST update the threat model, with a verifying test for each mitigation. Decisions
   that are costly to reverse MUST be recorded with the rejected options.
3. **Build**: Security, limits and refusal tests MUST be part of the task that introduces the risk, never a
   later hardening phase. All code is production code. Throwaway prototypes are not used.
4. **Gate**: Formatting, Clippy with warnings denied, tests, documentation build, `cargo deny` and
   `cargo audit` MUST pass before a change is handed over for review. CI MUST build and test on both macOS
   and Linux. Dependency checks MUST also run on a schedule.
5. **Review**: Every change MUST be reviewed before merge. Critical and High findings block the merge.
   Lint and advisory exceptions MUST be narrow and carry a reason. Advisory exceptions MUST also carry a
   date to revisit.
6. **Milestones**: M1 to M4 MUST be completed in order, each with its required evidence recorded (section 8
   of the baseline). If the approved audience of a group cannot be enforced, group sending MUST stay
   disabled.

### After Every Code Change

1. Format with `cargo fmt`. Its output is authoritative for Rust. Use the IDE formatter only for files that
   `cargo fmt` does not cover.
2. Run Clippy and resolve every warning.
3. When a JetBrains IDE is connected through MCP, inspect each changed file and resolve every warning.
4. Check the changed files against [Sonar's Rust rules](../../docs/setup.md#step-8-sonars-rust-rules) and
   resolve every violation. Lint MUST enforce each rule it can. The rest are checked in review. No Sonar
   server is used.
5. Run the affected tests.

A false positive MAY be suppressed as narrowly as possible, with a written reason. A check that cannot run
MUST be reported as skipped, with the cause.

### Writing Documents

These rules apply to every Markdown file written for this project, including this one. Installed skills are
excluded.

- A document MUST start with what its reader needs to know or do. Use plain words, short sentences and active
  voice. Explain a technical term where it first appears.
- State each rule, decision and limit in full in one document. Other documents MUST link to it or cite its ID.
  A contract, requirement or test may repeat the exact value it needs.
- Every sentence MUST help the reader decide, build, test or operate something. Remove filler, repeated points,
  empty optional sections, sample text and template instructions.
- Use a table, diagram or example only when it is clearer than a sentence.
- Shortening MUST NOT remove or weaken a requirement, limit, denied case, reason or open question.
- New or rewritten prose MUST be edited with the `no-ai-slop` skill before it is handed over. Commands, code, IDs,
  contract formats and the words MUST and MUST NOT stay exact. If the skill is not available, apply the rules
  above and report the edit as skipped.
- An existing document MUST meet these rules when it is next changed. Fix the sections being changed, not the
  whole file.

## Governance

- **Precedence**: This constitution comes first, then the requirements baseline, feature specs, plans, tasks
  and skill guidance. A conflict MUST be resolved by changing the lower document or amending the higher
  one, never by ignoring either.
- **Amendments**: Changes require a written reason, the project owner's approval and an updated Sync Impact
  Report. Affected templates and active specs, plans and tasks MUST be updated in the same change.
- **Versioning**: MAJOR removes or redefines a principle incompatibly. MINOR adds a principle or section or
  materially expands one. PATCH clarifies without changing meaning.
- **Exceptions**: Principles I to VI, IX and X cannot be waived in a plan. They change only by amendment. An
  exception to Principle VII or VIII MUST be justified in the plan's Complexity Tracking table, including
  the simpler option rejected.
- **Compliance**: Every plan and review MUST check compliance. The constitution MUST be reviewed at the end of
  each milestone and whenever the baseline changes.

**Version**: 2.0.0 | **Ratified**: 2026-12-21 | **Last Amended**: 2026-12-23
