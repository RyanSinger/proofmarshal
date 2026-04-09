# Meta-Agent Notes

Record observations here after each generation. When a pattern recurs enough to be reusable, promote it to a learned agent (procedure) or domain skill (knowledge). Distill this file at round boundaries or when it gets too long. Git preserves the full history.

---

## Gen 1 (exploration)

Combined both variants (no file overlap). A added proof serialization and Leaf/PerfectTree validation. B rewrote the README with use cases and proof API docs. Had to fix README manually since B worked from default branch (missing proof.rs) and marked proofs as "planned."

**What worked:** Combining orthogonal variants. Proof serialization is straightforward (length-prefixed digests + direction bytes). README use cases are concrete and practical.

**What didn't work:** Task agents couldn't run baseline-sync.sh due to sandbox permissions. The 0.7.0 script approach is better but agents still need Bash. B's README said "nightly Rust required" and "proof API planned" because it didn't see the current branch. Had to manually fix both.

**Ratchet:** Added "clean compiler warnings" since we have 37+ warnings.

**Remaining gaps:** MMR validate() not done. Validation tamper tests needed. 37+ compiler warnings.
