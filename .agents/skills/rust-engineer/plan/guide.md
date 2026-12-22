# Plan

Turn a goal into ordered tasks that each end in something verifiable. Output: `templates/implementation-plan.md`.

## 1. Understand before slicing

- Restate the goal and the acceptance criteria. Mark what you are assuming.
- Read the code that will change and its callers. Name real files and functions; a plan written without looking is a guess.
- Note the constraints: MSRV, features, `no_std`, public API stability, on-disk or wire formats that existing data depends on.

## 2. Retire risk first

Anything uncertain (an unfamiliar crate, a lifetime-heavy API shape, whether a future will be `Send`, FFI behaviour) gets a small throwaway spike early, with the question it answers.

## 3. Slice

A good order for Rust:

1. Types, errors and signatures that compile.
2. Pure core logic with its tests.
3. Adapters: I/O, database, network.
4. Wiring and configuration.
5. Hardening: limits, fuzz targets, load behaviour, docs.

Each task leaves the tree compiling with tests green, and is small enough to review in one sitting. Prefer a thin end-to-end path early over finishing one layer completely.

Security work is part of the task that introduces the risk, not a final phase: the task that adds an endpoint also adds its authentication, limits and rejection tests.

## 4. Specify each task

Files touched; signatures added or changed; the tests to write first (including what must be rejected); the command that proves it works; threat or invariant IDs it covers; what it depends on.

## 5. Check the Rust-specific hazards

- A new dependency: its own vetting step (`engineer/supply-chain.md`).
- A public API change: semver impact (`cargo semver-checks`).
- Async: `Send` bounds and cancellation behaviour.
- Borrowed data stored in structs: lifetimes spread to every user.
- Traits: orphan rule, `dyn` compatibility.
- Features: additive only; test the combinations.
- Formats: old data or old peers still readable; a rollback path.
- New `unsafe`: justification, Miri coverage, a reviewer.

## 6. Agree, then execute

If the work is large, ambiguous or hard to reverse, show the plan and wait. Otherwise proceed and keep the plan's status current. When reality differs from the plan, change the plan and say why.
