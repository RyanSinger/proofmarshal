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
