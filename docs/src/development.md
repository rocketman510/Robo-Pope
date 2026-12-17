# Development and testing

Robo-Pope's tests serve as executable behavior contracts. When changing a public API or implementation detail, review the design document, related tests, and current rustdoc before editing.

## Repository references

- Public Page API design contract: §spec/Page API.md§.
- Application-command and audit design/implementation record: §spec/Command API Implementation Plan.md§.
- Unit tests: §src/tests§.
- Integration tests: §tests/framework_integration.rs§.
- Runnable showcase: §src/main.rs§.
- Library crate root: §src/lib.rs§.

The design contract explains intended behavior. The implementation and tests establish what this branch currently does. When they disagree, do not quietly document a planned behavior as implemented; resolve the discrepancy deliberately.

## Local verification

Run the standard test suite:

~~~sh
cargo test --all-targets
~~~

Compile all targets without executing the tests:

~~~sh
cargo test --all-targets --no-run
~~~

Check formatting:

~~~sh
cargo fmt --all -- --check
~~~

Build the Rust API reference:

~~~sh
cargo doc --no-deps
~~~

Build the user guide:

~~~sh
mdbook build docs
~~~

## Understanding cargo test output

Cargo runs separate test targets. This project has a library target, a binary target, integration-test targets, and documentation tests.

A target can report zero tests and still be compiled successfully. For example, src/main.rs normally has no unit tests of its own. Each integration-test file is a separate test target. The final doc-test phase is also separate.

## Interaction failure reporting

The demonstration binary requires ROBO_POPE_ERROR_CHANNEL_ID. Its value is a nonzero numeric Discord channel ID with bot send-message access. App configuration registers one typed failure Page and reports callback failures from command, component, and Modal execution through a shared dispatch boundary.

The report contains only owned interaction metadata and the complete anyhow error chain in an attached text file. A reporting failure is logged separately and does not replace the callback error. The reporter does not acknowledge or respond to the originating interaction.

## Documentation rules for contributions

When changing a public method:

1. Update its rustdoc comment in the source file.
2. Update the relevant book chapter and examples.
3. Update or add tests that establish the behavior.
4. Update the constraints reference if a validation limit changes.
5. Run the commands above.

Use complete examples with the current public API. Do not copy signatures from an old design sketch if the implementation has changed.

## Rustdoc conventions

Good Rustdoc should answer:

- What does the item represent?
- When should it be used?
- What are the important arguments and return values?
- What errors or validation rules should callers expect?
- How does it relate to other public types?

Prefer short runnable examples where practical. Use no_run only when the example should compile but requires external services to execute. Avoid leaving pseudo-code in a block that looks like a complete working example.
