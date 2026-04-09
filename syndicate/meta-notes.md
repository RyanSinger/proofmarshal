# Meta-Agent Notes

Record observations here after each generation. When a pattern recurs enough to be reusable, promote it to a learned agent (procedure) or domain skill (knowledge). Distill this file at round boundaries or when it gets too long. Git preserves the full history.

---

## Gen 1 (exploration)

Two variants run in parallel: A (bottom-up: internals) and B (top-down: docs/surface). Both produced good complementary work. Merged both onto the branch instead of picking one winner.

**What worked:** Splitting by layer (internals vs surface) produced non-conflicting changes that combined well. A fixed 26 FIXME errors, updated Load/Save trait impls across proofmarshal-core, added 27 tests, removed 4 unnecessary nightly features. B wrote a comprehensive README, added doc comments to ~25 files, cleaned up macro visibility.

**What didn't work:** Neither variant could compile-verify because Rust nightly isn't installed. The combined changes touch trait signatures extensively (Load impls) and bump thiserror from 1.x to 2.x, which has breaking API changes. High risk of compilation failures.

**Ratchet:** Added criterion "compilation verification" since we can't currently validate any changes actually compile.

**Key risk:** thiserror 2.x migration. It no longer auto-infers `#[source]`. The sha2 0.9 to 0.10 migration also changes the Digest trait import pattern.

## Gen 2 (exploration)

Again merged both variants. A (constrain) deleted 1,401 lines of dead code across 10 deleted files. B (decompose) added 52 tests.

**What worked:** Dead code deletion was aggressive but clean. Every deleted file was genuinely unreferenced. Test coverage now spans all major types.

**What didn't work:** Variant A crashed (socket error) partway through but still got significant work done. Score dropped from 4.0 to 3.75 because "stable Rust" criterion replaced "modernized foundation" (which scored 5) and currently scores 1.

**Ratchet:** Raised: "modernized foundation" replaced with "runs on stable Rust" per user feedback. This is the highest priority gap.

**Next priority:** Removing nightly features (! to Infallible, arbitrary_self_types). This is the biggest remaining blocker for both "runs on stable Rust" and "compilation verification" criteria.

## Gen 3 (exploration)

Two variants for nightly removal. A did mechanical replacements (! to Infallible, .into_ok() to .unwrap()) but kept arbitrary_self_types. B did everything A did plus redesigned IntoOwned trait (self: RefOwn to this: RefOwn), removing all nightly features. B was the clear winner.

**What worked:** The IntoOwned redesign was surprisingly clean. Changing `self:` to `this:` in the trait definition and updating 5 impl sites was straightforward. Most call sites already used function syntax. Only one test needed updating.

**What didn't work:** Both variants modified files that were deleted in gen 2 (encoder.rs, validate.rs, etc.) because the worktree baseline-sync bug means task agents work from the default branch, not syndicate/run-1. Had to filter these out during merge.

**Coherence flag response:** Flag from gen 2 was about score drop from criteria change. Addressed it by achieving 5/5 on the new stable Rust criterion. Score recovered from 3.75 to 4.25.

**Phase transition eligibility check:** 3 exploration gens complete. Multiple genuinely different approaches tried (bottom-up vs top-down, constrain vs decompose, rewrite vs invert). Remaining gaps: compilation verification (1/5, blocked by no Rust toolchain), working core path (4/5), doc comments (4/5). Consider transitioning if compilation can be addressed.

**Compilation unblocked:** Installed stable Rust 1.94.1. Fixed 6 compilation errors (array Save bounds, Display vs Debug on ZoneId, From Infallible for error types, missing test imports). Fixed 1 test bug (commit_different_types assumed u8(1) != u16(1) but both pad identically). All 133 tests pass. Score jumps to 4.75.

**Transition rationale:** Ready for convergence. Explored bottom-up (internals first), top-down (docs first), constrain (remove dead code), decompose (add tests), rewrite (mechanical replacement), and invert (redesign traits). The winning approach was layer-by-layer: each gen addressed a different layer (internals, surface, nightly removal) and variants within each gen were merged rather than picked. The only remaining 4/5 criteria are working core path (Save still needs a concrete end-to-end demo) and doc comments (good coverage but not 100%). Everything else is at 5/5.
