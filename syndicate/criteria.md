# Criteria

1. **Proof serialization**: `PerfectTreeProof` and `MMRProof` can be converted to/from bytes so proofs can be transmitted or stored.

2. **Validation on load**: Loading a PerfectTree or Leaf from untrusted bytes verifies that stored digests match recomputed hashes. Corrupted data is rejected, not silently accepted.

3. **README documents proof API**: The README shows how to generate a proof, serialize it, transmit it, and verify it on the other side.

4. **README explains use cases**: The README explains concrete use cases for the library (audit trails, certificate transparency style logs, verifiable data exports, etc.) so a potential user understands why they'd reach for it.

5. **Tests prove correctness**: Serialization round-trips work. Validation rejects tampered data. Each feature has tests.

6. **Compiles and passes**: All changes build on stable Rust, all tests pass.
