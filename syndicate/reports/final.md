# Dissolution Report

## Outcome

Proofmarshal now has working inclusion proofs, proof serialization, validation on load, and a README that explains what the library does and why you'd use it.

## Stopping Reason

Convergence: all 6 criteria at 5/5 after gen 2.

## Rounds Summary

Single round (job mode). 2 generations, 3 variants (2 combined in gen 1, 1 direct in gen 2).

## What Was Learned

**Combining orthogonal variants works well.** Gen 1 had code changes (proof serialization, validation) and documentation changes (README rewrite). Zero file overlap, clean merge.

**Task agents still struggle with sandbox permissions.** The baseline-sync.sh approach in syndicate 0.7.0 is cleaner but agents still can't run it. Falling back to `git checkout <branch> -- .` works.

**Proof verification was trickier than expected.** The initial implementation had path ordering wrong (root-to-leaf vs leaf-to-root). A single `.rev()` fixed it, but it required understanding the actual blob encoding to debug.

**MMR validation through leaf traversal is simpler than tree structure traversal.** Instead of navigating the PeakTree/InnerDyn hierarchy (which has complex Dyn/sized type splits), just iterating through all leaves by index and validating each one works fine.

## Deliverable

Changes on `syndicate/run-3`:

1. **Proof serialization**: `to_bytes()` / `from_bytes()` on PerfectTreeProof and MMRProof
2. **Validation on load**: `validate()` on Leaf, PerfectTree, and MMR checks cached digests
3. **README**: 5 concrete use cases (audit trails, verifiable exports, CT logs, Bitcoin anchoring, tamper-evident config) and proof API documentation with code example
4. **Zero compiler warnings** on stable Rust, 161 tests pass
