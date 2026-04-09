# Criteria

1. **Working core path**: A user can Load/Save basic types (primitives, simple structs) through a zone and round-trip them correctly. Save implementation is functional, not skeletal.

2. **Modernized foundation**: Edition 2021, updated dependencies, reduced reliance on unstable nightly features where stable alternatives now exist.

3. **Real error types**: All `#[error("FIXME")]` replaced with meaningful error variants that help users diagnose problems.

4. **Test coverage for core traits**: Blob, Load, Save, MaybeValid, Bag have tests proving round-trip correctness. Collections (PerfectTree, MMR) have at least basic construction/access tests.

5. **README with use case narrative**: Explains what proofmarshal is for (audit trails, single-use seals, sealchain), who it's for, and shows a concrete example. Not just trait listings.

6. **Doc comments on public API**: Every public trait, type, and method has a doc comment explaining what it does and when you'd use it.

7. **Remove dead code**: No commented-out modules, no blanket `#[allow(dead_code)]` suppressions. Either restore or cut abandoned directions. A usable library has a clean surface.

8. **Compilation verification**: All changes compile successfully on nightly Rust. Tests pass. No regressions from dependency upgrades or trait signature changes.
