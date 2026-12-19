# Implementation Plan: Database Manager

## 1. Governing specification

This plan governs the implementation process for the [Generic Versioned Database Manager](Database%20Manager.md). The specification is the source of truth for required behavior, public contracts, constraints, and acceptance criteria.

This document deliberately describes **how the work is to be carried out**, not what API or behavior should be invented. Do not reinterpret, weaken, or expand the specification. If an implementation detail is genuinely unresolved, choose the simplest design that satisfies the specification, document the reasoning during Blue phase, and add tests for the resulting contract.

The work is additive. The Database Manager introduces a new API and must not change existing application behavior.

## 2. Non-negotiable constraints

- Follow the Red-Green-Blue TDD cycle described below. Do not skip phases or write production implementation before a relevant failing test exists.
- Apply F.I.R.S.T. principles to every test: Fast, Isolated, Repeatable, Self-validating, and Timely.
- Write as many focused tests as are necessary to establish confidence in the complete specified contract. There is no arbitrary test-count target or upper limit.
- Do not modify, weaken, delete, rename, or otherwise rewrite existing tests to accommodate this feature. Existing tests describe behavior that this additive change must preserve.
- Add unit tests under `src/tests/`, following the existing test-module organization and registration conventions.
- Add integration tests under the repository-root `tests/` directory. These tests must exercise the public API as an external consumer would.
- Do not put integration tests in `src/tests/`. Do not put unit tests in the repository-root `tests/` directory.
- Do not write or update feature documentation until Green phase is complete. Documentation is part of Blue phase.
- Do not make unrelated refactors, cleanup changes, or behavioral changes.
- Do not declare completion merely because the code compiles. The specification's acceptance criteria and the test suite must be satisfied.

## 3. Test-driven development cycle

Every meaningful behavior or contract should move through the following cycle.

### Red phase

1. Identify a small, externally meaningful behavior or invariant from the specification.
2. Write the test before writing the production code needed to satisfy it.
3. Run the narrowest relevant test command and confirm that the new test fails for the intended reason.
4. Distinguish a genuine missing-behavior failure from a broken test, compilation problem, invalid fixture, or unrelated environmental failure.
5. Keep the test focused. A failure should make it clear which contract is not yet satisfied.

Tests must not be written merely to mirror an implementation that already exists. They must express the behavior required by the specification.

Where a contract is enforced by Rust's type system, test both valid usage and invalid usage where practical. Compile-fail tests may be introduced if they provide reliable evidence that an invalid version chain or missing migration implementation is rejected at compile time. Keep such tests isolated and repeatable.

### Green phase

1. Implement only what is necessary to make the current failing test pass.
2. Avoid speculative abstractions and premature generalization.
3. Run the relevant test again and confirm that it now passes.
4. Run the broader relevant test set frequently enough to catch regressions early.
5. Continue the Red-Green cycle until the behavior and all related edge cases are covered.

Green phase is complete only when the planned tests for the specification pass and the implementation is functionally complete. Do not begin feature documentation before this point.

### Blue phase

Blue phase is a deliberate review and improvement phase, not an opportunity for broad redesign.

Review the implementation as a hostile but competent API consumer and maintainer. Assume someone can use the public API correctly, in ways the specification permits, and look for ways the implementation could still fail, corrupt data, violate an invariant, deadlock, race, or become impossible to extend safely.

Review at least:

- Whether the public API makes invalid states difficult or impossible to express.
- Whether the type-level version chain actually enforces the promised compile-time relationships.
- Whether historical deserialization and migration remain separate from persistence.
- Whether intermediate migration results are persisted in the required order.
- Whether partial failures leave the database in a valid, recoverable state.
- Whether revision allocation and append operations remain correct under concurrency, including separate manager instances sharing a table.
- Whether same-identity retrieval and migration are serialized without unnecessarily blocking unrelated identities.
- Whether transaction boundaries preserve append-only behavior.
- Whether defaults and recovery values can ever escape before persistence succeeds.
- Whether a database failure can be mistaken for malformed data or trigger an unsafe fallback.
- Whether future-version data can be accidentally overwritten or downgraded.
- Whether asynchronous callers can accidentally block executor threads.
- Whether errors retain enough context to diagnose the identity, revision, schema version, and failed operation.
- Whether timestamps are ever incorrectly used as revision-ordering authority.
- Whether public behavior is adequately covered without tests depending on private implementation details.

For every concrete defect found, or every plausible architectural weakness that could violate a specified guarantee:

1. Formulate the concern as a testable failure scenario.
2. Write a regression test that demonstrates the concern.
3. Run the test and establish whether the suspected defect is real.
4. If the test fails, return to Red-Green: fix the defect with the smallest appropriate change, then rerun the test and relevant suite.
5. If the test passes, retain it when it protects a meaningful contract and explain why it matters. Do not add tests for purely hypothetical behavior that cannot violate a requirement or public contract.

Do not dismiss a concern because the current implementation happens to pass ordinary happy-path tests. Try to expose the failure with realistic boundary conditions, failure injection, repeated operations, and concurrency.

After the architectural review and any resulting regression cycles are complete, write the feature documentation. Documentation must describe the actual public API and its real behavior, not an aspirational or outdated design. Keep it consistent with the governing specification and the final implementation.

## 4. Test placement and organization

Follow the repository's existing test conventions rather than introducing a parallel testing structure.

### Unit tests: `src/tests/`

Place unit tests in `src/tests/`, registered through the existing test module structure. Add focused Database Manager test modules as appropriate.

Unit tests should isolate individual contracts and internal components where doing so produces useful, stable tests. Use in-memory or temporary SQLite databases and controlled fixtures. Avoid dependence on external services, user state, network access, wall-clock timing, or test execution order.

The unit-test suite should cover all relevant areas, including:

- Version metadata and root-version behavior.
- Type-level predecessor and migration constraints.
- Serialization and deserialization of each supported schema fixture.
- Historical-version discovery and sequential migration.
- Missing migration-chain detection.
- Migration error propagation and context.
- Intermediate migration result ordering.
- Table creation and manager/table isolation.
- Identity scoping and revision allocation.
- Snapshot serialization and append-only persistence.
- Revision metadata and timestamp retrieval.
- Error classification and propagation.
- Blocking-work boundary behavior where it can be tested deterministically.
- Recovery and default-value policy behavior at the smallest practical boundary.

Use reusable test fixtures and helpers where they reduce duplication without hiding the behavior under test.

### Integration tests: repository-root `tests/`

Create one or more dedicated integration test files under `tests/`. Integration tests must import and use the public Database Manager API in the same manner as downstream application code.

Integration tests are strongly recommended and expected for this feature. They should test complete workflows against real SQLite behavior, using temporary on-disk databases when persistence across connections or manager instances matters.

Cover end-to-end scenarios such as:

- Creating and using independent managers and their separate tables.
- Creating a new identity and retrieving its persisted default.
- Persisting successive complete snapshots and verifying revision history.
- Reopening a database and retrieving previously persisted records.
- Migrating a record through multiple historical schema versions.
- Confirming every migration hop appears as its own ordered revision.
- Confirming a partially completed migration resumes from the latest committed version.
- Confirming malformed data and recovery behavior preserve earlier revisions.
- Confirming future schema versions are rejected without mutation.
- Confirming failed writes never result in an unpersisted value being returned.
- Concurrent access to the same identity.
- Concurrent writes to different identities.
- Multiple manager instances operating on the same underlying table.
- Revision ordering and timestamp metadata across persisted history.
- Public API usability without access to private implementation details.

Integration tests should verify observable database state and public results, not private helper functions. Include assertions after reopening connections where necessary so tests establish that data was actually committed rather than merely retained in memory.

## 5. F.I.R.S.T. test quality

Every new test must satisfy these principles:

- **Fast:** Keep tests small and avoid unnecessary I/O. Use temporary SQLite databases only where the behavior requires them.
- **Isolated:** Each test owns its database, fixtures, and synchronization primitives. No test should depend on another test's execution or mutate shared persistent state.
- **Repeatable:** Use deterministic fixtures and synchronization. Do not rely on arbitrary sleeps, timing luck, machine-specific paths, or external services.
- **Self-validating:** Assert the required result and relevant invariants directly. A test must fail when the contract is broken and pass when it is satisfied.
- **Timely:** Write tests before the implementation they govern and keep feedback loops short by running narrow tests first.

For concurrency tests, coordinate execution with barriers, channels, or other explicit synchronization. Avoid using sleep-based tests as proof of race safety. Repeat stress-oriented scenarios where useful, but do not make correctness depend on probabilistic timing.

For persistence-failure tests, use controlled failure conditions or an appropriate test seam. Do not make the production API weaker solely to facilitate testing.

## 6. Regression protection

This feature is additive. Existing tests should remain unchanged throughout implementation.

Before feature work, establish a baseline by running the existing test suite and recording any pre-existing failures. Do not attribute baseline failures to this feature.

During implementation:

- Run the new focused tests during each Red-Green cycle.
- Run all existing unit tests and integration tests regularly.
- Run the complete project test suite before declaring Green complete.
- Compare failures against the baseline.
- Investigate any newly introduced failure rather than modifying an existing test to make it disappear.

If a pre-existing test fails because the new feature has genuinely changed existing behavior, treat that as a regression in the implementation and correct the implementation. Do not alter the old test.

## 7. Blue-phase documentation

Documentation is written only after Green phase has completed and the Blue-phase review has been performed.

Document the finished public API and the concepts necessary to use it correctly. Include, where applicable:

- How consumers construct and configure a manager.
- How consumers retrieve and persist current model values.
- How model versions declare their predecessor and migration.
- How defaults and recovery policies behave.
- How lazy migration affects retrieval and revision history.
- How revision metadata and history are queried.
- What errors callers should expect and how they are distinguished.
- Any important concurrency or asynchronous execution guarantees.
- Minimal examples that compile against the actual public API.

Follow the repository's existing documentation conventions and place documentation in the appropriate existing documentation location. Do not duplicate the specification or turn documentation into a second competing specification.

Documentation must not claim guarantees that are not implemented and tested. If the implementation reveals an ambiguity or contradiction in the governing specification, do not silently document a new interpretation. Record the issue and resolve it against the specification before completion.

## 8. Completion checklist

The work is complete only when all of the following are true:

- [ ] The Database Manager specification's acceptance criteria have been checked against the implementation.
- [ ] The existing test suite passed at baseline or its pre-existing failures are recorded.
- [ ] New unit tests are located under `src/tests/`.
- [ ] New integration tests are located under the repository-root `tests/` directory.
- [ ] Tests cover the complete public contract, including failure paths and concurrency guarantees.
- [ ] Every new test was observed failing for the intended reason before its behavior was implemented, except tests that are specifically added during Blue-phase regression review.
- [ ] Green phase completed before feature documentation was written.
- [ ] Blue phase included a hostile architectural and API review.
- [ ] Every concrete Blue-phase concern was tested; confirmed defects were fixed through another Red-Green cycle.
- [ ] Existing tests were not modified to accommodate the feature.
- [ ] Existing behavior remains unchanged.
- [ ] All new and existing tests pass.
- [ ] Documentation reflects the final implementation and is consistent with the specification.
- [ ] No unrelated code or documentation changes were introduced.
