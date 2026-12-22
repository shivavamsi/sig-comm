---

description: "Task list template for feature implementation"
---

# Tasks: [FEATURE NAME]

**Input**: Design documents from `/specs/[###-feature-name]/`

**Before coding**: No open clarifications or unconfirmed assumptions in spec.md (Constitution IX).

**Prerequisites**: plan.md (required), spec.md (required for user stories), research.md, data-model.md, contracts/

**Rules**: Principles III, VI and VII and [After Every Code Change](../../.specify/memory/constitution.md#after-every-code-change)
apply to every task. Do not repeat them here.

**Tests**: Test tasks are REQUIRED for every user story (Constitution VI). Cover expected behavior, refusals, limits and crash recovery where they apply.

**Organization**: Tasks are grouped by user story to enable independent implementation and testing of each story.

<!--
  WRITING: Follow "Writing Documents" in .specify/memory/constitution.md. Link to rules instead of repeating
  them. Delete these comments, sample text and unused optional sections from the finished file.
-->

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (e.g., US1, US2, US3)
- Include exact file paths in descriptions

## Path Conventions

- **Single project**: `src/`, `tests/` at repository root
- **Web app**: `backend/src/`, `frontend/src/`
- **Mobile**: `api/src/`, `ios/src/` or `android/src/`
- Paths shown below assume single project - adjust based on plan.md structure

<!--
  ============================================================================
  IMPORTANT: The tasks below are SAMPLE TASKS for illustration purposes only.

  The /speckit-tasks command MUST replace these with actual tasks based on:
  - User stories from spec.md (with their priorities P1, P2, P3...)
  - Feature requirements from plan.md
  - Entities from data-model.md
  - Endpoints from contracts/

  Tasks MUST be organized by user story so each story can be:
  - Implemented independently
  - Tested independently
  - Delivered as an MVP increment

  DO NOT keep these sample tasks in the generated tasks.md file.
  ============================================================================
-->

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Project initialization and basic structure

- [ ] T001 Create project structure per implementation plan
- [ ] T002 Initialize [language] project with [framework] dependencies
- [ ] T003 [P] Configure linting, formatting, dependency checks and CI on macOS and Linux

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Core infrastructure that MUST be complete before ANY user story can be implemented

**⚠️ CRITICAL**: No user story work can begin until this phase is complete

Examples of foundational tasks (adjust based on your project):

- [ ] T004 Setup database schema and migrations framework
- [ ] T005 [P] Implement authentication/authorization framework
- [ ] T006 [P] Setup API routing and middleware structure
- [ ] T007 Create base models/entities that all stories depend on
- [ ] T008 Configure error handling and logging infrastructure
- [ ] T009 Setup environment configuration management

**Checkpoint**: Foundation ready - user story implementation can now begin in parallel

---

## Phase 3: User Story 1 - [Title] (Priority: P1) 🎯 MVP

**Goal**: [Brief description of what this story delivers]

**Independent Test**: [How to verify this story works on its own]

### Tests for User Story 1 (REQUIRED) ⚠️

> **NOTE: Write these tests FIRST, ensure they FAIL before implementation**

- [ ] T010 [P] [US1] Contract test for [endpoint] in tests/contract_[name].rs
- [ ] T011 [P] [US1] Integration test for [user journey] in tests/integration_[name].rs, including refusals, limits and crash recovery

### Implementation for User Story 1

- [ ] T012 [P] [US1] Create [Entity1] model in src/models/[entity1].rs
- [ ] T013 [P] [US1] Create [Entity2] model in src/models/[entity2].rs
- [ ] T014 [US1] Implement [Service] in src/services/[service].rs (depends on T012, T013)
- [ ] T015 [US1] Implement [endpoint/feature] in src/[location]/[file].rs
- [ ] T016 [US1] Add validation and error handling
- [ ] T017 [US1] Add logging for user story 1 operations

**Checkpoint**: At this point, User Story 1 should be fully functional and testable independently

---

## Phase 4: User Story 2 - [Title] (Priority: P2)

**Goal**: [Brief description of what this story delivers]

**Independent Test**: [How to verify this story works on its own]

### Tests for User Story 2 (REQUIRED) ⚠️

- [ ] T018 [P] [US2] Contract test for [endpoint] in tests/contract_[name].rs
- [ ] T019 [P] [US2] Integration test for [user journey] in tests/integration_[name].rs

### Implementation for User Story 2

- [ ] T020 [P] [US2] Create [Entity] model in src/models/[entity].rs
- [ ] T021 [US2] Implement [Service] in src/services/[service].rs
- [ ] T022 [US2] Implement [endpoint/feature] in src/[location]/[file].rs
- [ ] T023 [US2] Integrate with User Story 1 components (if needed)

**Checkpoint**: At this point, User Stories 1 AND 2 should both work independently

---

## Phase 5: User Story 3 - [Title] (Priority: P3)

**Goal**: [Brief description of what this story delivers]

**Independent Test**: [How to verify this story works on its own]

### Tests for User Story 3 (REQUIRED) ⚠️

- [ ] T024 [P] [US3] Contract test for [endpoint] in tests/contract_[name].rs
- [ ] T025 [P] [US3] Integration test for [user journey] in tests/integration_[name].rs

### Implementation for User Story 3

- [ ] T026 [P] [US3] Create [Entity] model in src/models/[entity].rs
- [ ] T027 [US3] Implement [Service] in src/services/[service].rs
- [ ] T028 [US3] Implement [endpoint/feature] in src/[location]/[file].rs

**Checkpoint**: All user stories should now be independently functional

---

[Add more user story phases as needed, following the same pattern]

---

## Phase N: Polish & Cross-Cutting Concerns

**Purpose**: Improvements that affect multiple user stories

- [ ] TXXX [P] Documentation updates in docs/
- [ ] TXXX Review names, structure and remaining comments for readability
- [ ] TXXX Performance optimization across all stories
- [ ] TXXX [P] Close remaining test gaps found in review
- [ ] TXXX Security review of the complete feature, including the threat model
- [ ] TXXX Measure affected resource budgets and record results
- [ ] TXXX Run all quality gates and record passed, failed and skipped checks
- [ ] TXXX Run quickstart.md validation

---

## Dependencies & Execution Order

Setup → Foundational → user stories in priority order → Polish. Foundational tasks block every story.

[List only the dependencies that differ from this order, such as a story that needs another story's work]

---

## Parallel Example: User Story 1

```bash
# Launch all tests for User Story 1 together:
Task: "Contract test for [endpoint] in tests/contract_[name].rs"
Task: "Integration test for [user journey] in tests/integration_[name].rs"

# Launch all models for User Story 1 together:
Task: "Create [Entity1] model in src/models/[entity1].rs"
Task: "Create [Entity2] model in src/models/[entity2].rs"
```

---

## Implementation Strategy

Finish Setup, Foundational and User Story 1, then test that story on its own before starting the next. Add one
story at a time without breaking earlier ones. Agents list changed files after each task and never run git.
