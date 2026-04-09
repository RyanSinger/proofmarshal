# Meta-Agent Notes

Record observations here after each generation. When a pattern recurs enough to be reusable, promote it to a learned agent (procedure) or domain skill (knowledge). Distill this file at round boundaries or when it gets too long. Git preserves the full history.

---

## Gen 1 (exploration)

Two variants run in parallel: A (bottom-up: internals) and B (top-down: docs/surface). Both produced good complementary work. Merged both onto the branch instead of picking one winner.

**What worked:** Splitting by layer (internals vs surface) produced non-conflicting changes that combined well. A fixed 26 FIXME errors, updated Load/Save trait impls across proofmarshal-core, added 27 tests, removed 4 unnecessary nightly features. B wrote a comprehensive README, added doc comments to ~25 files, cleaned up macro visibility.

**What didn't work:** Neither variant could compile-verify because Rust nightly isn't installed. The combined changes touch trait signatures extensively (Load impls) and bump thiserror from 1.x to 2.x, which has breaking API changes. High risk of compilation failures.

**Ratchet:** Added criterion "compilation verification" since we can't currently validate any changes actually compile.

**Key risk:** thiserror 2.x migration. It no longer auto-infers `#[source]`. The sha2 0.9 to 0.10 migration also changes the Digest trait import pattern.
