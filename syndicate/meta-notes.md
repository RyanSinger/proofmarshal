# Meta-Agent Notes

Record observations here after each generation. When a pattern recurs enough to be reusable, promote it to a learned agent (procedure) or domain skill (knowledge). Distill this file at round boundaries or when it gets too long. Git preserves the full history.

---

## Run 2 context

Run 1 made proofmarshal maintainable: stable Rust, tests, docs, dead code removal. Run 2 makes it useful: the library has working Merkle trees and serialization but lacks the features that would make someone actually use it.

Key findings from codebase audit:
- `MMR::to_commitment()` and `HashBag::to_commitment()` are `todo!()` and panic
- `PairDyn::to_commitment` has a bug: hashes left child twice instead of left+right
- No Merkle inclusion proofs anywhere (can't prove an item exists in a tree)
- `MaybeValid::trust()` does nothing; no actual validation
- Array blob decode is `todo!()`
- No disk persistence, no Bitcoin, no networking

The core gap: you can build trees and serialize them, but you can't do anything cryptographically useful with the result. No proofs, no verification.

## Gen 1 (exploration)

Merged both variants. A fixed commitments (PairDyn bug, MMR/HashBag to_commitment). B added inclusion proof types.

**What worked:** Commitment fixes were straightforward. PeakTree already had Commit impl, so MMR just delegates. Proof generation mirrors the existing `get()` traversal pattern.

**What didn't work:** Proof verification assumed wrong blob layout (1-byte height instead of 8-byte InnerLength for pairs). The real fix was simpler: path was collected root-to-leaf but iterated leaf-to-root. Just needed `.rev()`. Also, task agents couldn't run cargo test in worktrees due to sandbox restrictions.

**Key learning:** MMR proof verification is against peak root, not full MMR commitment. The MMR commitment doesn't easily decompose for per-peak verification. This is a design limitation worth noting.

**Ratchet:** Added criterion "README documents proof API" since the new features aren't discoverable.

**Remaining gaps:** Proof serialization (1/5), validation on load (1/5).
