# Proofmarshal

Proofmarshal is a Rust framework for building authenticated (Merkle) data structures with a serialization layer that abstracts over storage backends. It lets you define data structures once and use them transparently whether the data lives on the heap, on disk, or across the network. Every node in the tree carries a cryptographic commitment, so any subset of the data can be verified independently.

## Use Case

The target use case is **audit trails for sensitive applications**, anchored in a chain of single use seals (sealchain) backed by Bitcoin UTXOs. Each entry in the audit trail is committed into a Merkle structure, and the root commitment is published via a Bitcoin transaction. This makes the trail tamper evident: anyone with the root hash can verify that a particular entry exists and has not been altered, without needing access to the full dataset.

## Crate Structure

The project is organized as a Cargo workspace with two crates:

**`hoard`** provides the low level serialization and pointer abstraction layer. It defines traits for binary serialization (`Blob`), deserialization (`Load`), and persistence (`Save`), all generic over a `Zone` that represents the storage backend. This is the foundation that makes it possible to work with data structures whose nodes may live in different storage locations.

**`proofmarshal-core`** builds on `hoard` to provide cryptographically authenticated data structures. It adds commitment traits (`Commit`, `CommitRef`) and concrete collection types including `Leaf`, `PerfectTree`, and `MMR` (Merkle Mountain Range). These collections are generic over both the pointer type and the digest algorithm.

## Key Concepts

### Zone Abstraction

All data structures are generic over a `Zone`, which represents where data is stored. The `Heap` zone stores data in memory (like `Box`). The `Key` zone references data by offset in a byte slice (like a memory mapped file). The `KeyMut` zone combines both, allowing copy on write semantics where clean data is read from storage and dirty data lives on the heap.

### MaybeValid Pattern

All deserialized data passes through `MaybeValid<T>`, a wrapper that signals the data has been decoded but not yet validated. You must explicitly call `.trust()` to extract the inner value. This makes it impossible to accidentally use unvalidated data from untrusted sources.

### Blob Serialization

The `Blob` trait provides fixed size binary serialization with no alignment requirements. Each sized type maps to a fixed length byte array. Structs are serialized by concatenating their fields. The `BlobDyn` trait extends this to dynamically sized types where the serialized length is determined by pointer metadata.

## Getting Started

Proofmarshal requires **nightly Rust** due to its use of several unstable features (`never_type`, `const_generics`, `arbitrary_self_types`, and others).

Add the dependency to your `Cargo.toml`:

```toml
[dependencies]
proofmarshal-core = { git = "https://github.com/proofmarshal/proofmarshal" }
```

Here is a minimal example that creates an MMR (the Merkle equivalent of a `Vec`) on the heap:

```rust
use hoard::prelude::*;
use proofmarshal_core::collections::mmr::MMR;

// Create an empty MMR storing u32 values on the heap.
let mut mmr = MMR::<u32, Heap>::new();

// Push values into it.
mmr.try_push(42).unwrap();
mmr.try_push(43).unwrap();

// Retrieve values by index.
assert_eq!(mmr.get(0).unwrap(), &42);
assert_eq!(mmr.get(1).unwrap(), &43);
```

## Status

This project is **pre 1.0 and experimental**. The API is unstable and will change. It is not yet suitable for production use. Contributions and feedback are welcome.

## License

Licensed under either of

 * Apache License, Version 2.0
   ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license
   ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache 2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
