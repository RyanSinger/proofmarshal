# Criteria

1. **Commitments work**: `to_commitment()` returns correct results for Leaf, PerfectTree, and MMR. The PairDyn left/right bug is fixed. No `todo!()` panics on any commitment path.

2. **Inclusion proofs**: A user can generate a proof that a specific item exists at a specific index in an MMR or PerfectTree, and independently verify that proof against the root commitment.

3. **Proof serialization**: Proofs can be serialized to bytes and deserialized back, so they can be transmitted or stored.

4. **Validation on load**: When loading from untrusted bytes, the library can verify that digests match the data. MaybeValid becomes meaningful.

5. **Tests prove correctness**: Each feature has tests demonstrating correct behavior and failure on tampered data.

6. **Compiles and passes**: All changes build on stable Rust, all tests pass.
