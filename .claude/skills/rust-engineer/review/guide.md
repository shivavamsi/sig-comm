# Review

Find what will hurt, show why, and say what was not checked. Read-only unless asked to fix.

## 1. Scope and trust

What is under review (diff, pull request, crate), what decision rides on it (merge, ship, audit), and who wrote it.

## 2. Look before you build

```bash
python3 <skill-folder>/review/scripts/risk_scan.py <project-folder>
```

The scanner only reads files. It lists potential build-time execution, then places worth reading. Its output is leads, not findings: it misses things and flags safe code. Inspect its skipped-file list and build configuration manually; the scanner cannot establish that a build is safe. `--include-tests` widens it; `--max 0` removes the per-rule cap.

For code you don't trust, before any `cargo` command read `.cargo/config*`, the toolchain file, every `build.rs` and proc-macro crate, and the `Cargo.toml` and `Cargo.lock` changes. Then build only in an isolated container or VM with no credentials, no network by default, and resource limits. If you can't isolate it, review by reading and say the code was not built.

## 3. Understand the change

Read the intent, then the code. For a diff, also read the callers of what changed and the types it touches: the worst bugs break an invariant far from the edited line. Write down what must stay true, then look for the path that breaks it.

## 4. Run the gates

For trusted or isolated code: `shared/gates.sh`. Don't hand-report what rustfmt already covers.

## 5. Read by priority

Work through `security-checklist.md`: soundness and access control first, style last. Follow each outside input from where it enters to where it is used, and each `unsafe` block to the facts its safety argument depends on. Check what is **absent**: the missing ownership check, limit, timeout or rejection test never shows up in a diff.

## 6. Prove it

For each finding, name the input or sequence that triggers it. Where you can run code, write a failing test or a Miri case. Label each one:

- **Confirmed**: reproduced.
- **Traced**: follows from the code, not run.
- **Question**: depends on something you can't see.

Drop anything you can't explain concretely. Guesses presented as facts make the whole report get ignored.

## 7. Report

Use `templates/review-report.md`, verdict first.

| Severity | Meaning | Merge? |
|---|---|---|
| Critical | Undefined behaviour from safe input, authentication or authorization bypass, remote code execution, data exposure or loss | block |
| High | Denial of service an outsider can trigger, secret leakage, broken invariant under realistic conditions | block |
| Medium | Needs unusual conditions, or another layer currently contains it | fix soon |
| Low | Hardening, maintainability, missing docs | optional |

Never conclude "this is secure". Say what you checked, how, and what you did not.
