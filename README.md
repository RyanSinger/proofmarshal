# Proofmarshal

A Rust framework for building authenticated (Merkle) data structures with a serialization layer that abstracts over storage backends. Proofmarshal lets you store data in Merkle trees and Merkle Mountain Ranges, serialize them to any backend (heap, disk, network), and produce cryptographic commitments that summarize the entire dataset in a single hash.

> **Pre-1.0 warning:** This library is under active development. APIs will change. Contributions and feedback are welcome.

## When Would You Use This?

### Audit Trails

Append entries to a Merkle Mountain Range (MMR) and publish the root hash. Each entry gets a deterministic position. Later, you can prove that a specific entry was part of the audit trail at a specific position, without revealing the other entries. The append only structure of the MMR means you can also prove the trail was never modified after the fact.

### Verifiable Data Exports

Export a subset of records along with Merkle inclusion proofs. The recipient verifies each record belongs to the published dataset by checking it against the root hash. They never need to download the full dataset. This is useful when a database publishes a commitment and individual users need to verify their own records.

### Certificate Transparency Style Logs

Build an append only log where clients can prove a certificate (or any record) was logged at a specific position. Monitors can verify the log is append only by checking that new roots are consistent extensions of previous roots. The MMR structure is well suited for this because appending never modifies existing nodes.

### Anchoring in Bitcoin

Publish the MMR root hash in a Bitcoin transaction using OP_RETURN. The blockchain timestamp proves the data existed at that point in time. Combined with single use seals (as in the sealchain design), you can bind each state transition to a specific UTXO, creating a system where ownership transitions are both provable and non replayable.

### Tamper Evident Configuration

Store system configuration in a PerfectTree. Any modification produces a new root hash. Operators can detect unauthorized changes by comparing the current root hash against a known good value. Because the tree is a binary Merkle tree, you can pinpoint exactly which configuration entry changed by walking the differing branches.

## Architecture

The project is split into two crates:

**`hoard`** provides the low level serialization and pointer abstraction. Key concepts:
- `Blob` / `BlobDyn`: Fixed size binary serialization with no alignment requirements.
- `Load` / `Save`: Deserialization and serialization via a polling mechanism.
- `Ptr` / `Zone`: Copy on write pointer traits and storage backend abstraction. The same data structures work whether stored on the heap, on disk, or over the network.
- `MaybeValid<T>`: Wraps deserialized data that has not been validated yet, enforcing a validation step before use.
- `Bag<T, P>`: Owns data behind a zone pointer (similar to `Box` but zone aware).

**`proofmarshal-core`** provides the cryptographic data structures:
- `Commit` / `HashCommit`: Traits and types for producing canonical cryptographic commitments (SHA-256 by default).
- `Leaf<T, P, D>`: A single item wrapped in a Merkle leaf node.
- `PerfectTree<T, P, D>`: A perfect binary Merkle tree holding exactly 2^n items.
- `MMR<T, P, D>`: A Merkle Mountain Range for dynamic length collections (the merkelized equivalent of a `Vec`).
- `HashBag<T, P, D>`: A `Bag` that caches its hash digest.

All collection types are generic over the pointer type `P` (which determines the storage backend) and the digest type `D` (defaulting to SHA-256).

## Getting Started

Builds on **stable Rust**. No nightly features required.

```
cargo build
cargo test
```

### Building an MMR and Serializing It

This example creates an MMR on the heap, appends items, retrieves them by index, and serializes the whole structure to a byte buffer.

```rust
use hoard::ptr::Heap;
use hoard::ptr::key::offset::OffsetSaver;
use hoard::ptr::key::{Key, Map};
use hoard::bag::Bag;
use proofmarshal_core::collections::mmr::MMR;

// Create an MMR on the heap
let mut mmr = MMR::<u16, Heap>::new();

// Append items (like Vec::push, but building a Merkle tree internally)
for i in 0..255 {
    mmr.try_push(i).unwrap();
}

// Retrieve by index
assert_eq!(mmr.get(0).unwrap(), &0u16);
assert_eq!(mmr.get(254).unwrap(), &254u16);

// Serialize to a byte buffer
let saver = OffsetSaver::new(&[][..]);
let (offset, buf) = saver.try_save(&mmr).unwrap();

// Deserialize and verify
let map: &[u8] = &buf;
let key = Key::<[u8]>::from_blob(offset, &map);
let bag: Bag<MMR<u16, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };

let loaded_mmr = bag.get();
assert_eq!(loaded_mmr.len(), 255);
for i in 0u16..255 {
    assert_eq!(loaded_mmr.get(i as usize).unwrap(), &i);
}
```

### Cryptographic Commitments

Every node in the tree produces a cryptographic commitment (a SHA-256 hash by default). Commitments compose: the root commitment summarizes the entire dataset.

```rust
use hoard::ptr::Heap;
use proofmarshal_core::commit::{Commit, HashCommit};
use proofmarshal_core::collections::leaf::Leaf;

// A leaf computes a hash commitment from its value
let leaf = Leaf::<u8, Heap>::new(42u8);

// The leaf's commitment matches the value's commitment
let value_commit = HashCommit::<u8>::new(&42u8);
let leaf_commit = HashCommit::<Leaf<u8>>::new(&leaf);

assert_eq!(value_commit.digest(), leaf_commit.digest());
```

### Inclusion Proofs

You can generate a Merkle inclusion proof for any item in a PerfectTree or MMR, then verify it against the root commitment without access to the full tree.

```rust
use hoard::ptr::{Heap, Get};
use proofmarshal_core::collections::perfecttree::PerfectTree;
use proofmarshal_core::commit::HashCommit;

// Build a tree
let a = PerfectTree::<u32, Heap>::new_leaf(10);
let b = PerfectTree::<u32, Heap>::new_leaf(20);
let c = PerfectTree::<u32, Heap>::new_leaf(30);
let d = PerfectTree::<u32, Heap>::new_leaf(40);
let left = PerfectTree::try_join(a, b).unwrap();
let right = PerfectTree::try_join(c, d).unwrap();
let tree = PerfectTree::try_join(left, right).unwrap();

// Compute the root digest (this is what you publish)
let root = HashCommit::<PerfectTree<u32, (), _>, _>::new(&tree).digest();

// Generate a proof for item at index 2
let proof = tree.prove(2).unwrap();

// A verifier with only the root digest and the proof can confirm
// that the item was included, without needing the full tree
assert!(proof.verify(&root));

// Proofs serialize to compact byte sequences for transmission
let bytes = proof.to_bytes();
let restored = PerfectTreeProof::from_bytes(&bytes).unwrap();
assert!(restored.verify(&root));
```

Proof types (`PerfectTreeProof<D>` and `MMRProof<D>`) contain only the O(log n) sibling hashes needed for verification.

## Key Design Patterns

- **MaybeValid pattern**: All deserialized data comes through `MaybeValid<T>`, enforcing a validation step before the data can be used. This prevents accidentally trusting unvalidated input.
- **Zone abstraction**: Data structures are generic over their storage zone. The same `MMR<T, Heap>` type becomes `MMR<T, Key<[u8]>>` when stored on disk, with no changes to the tree logic.
- **Copy on write**: Pointers track whether data is "dirty" (modified in memory) or "clean" (still at its original storage location). Serialization only writes what changed.
- **Generic digest**: All collection types are parameterized by digest algorithm, defaulting to SHA-256.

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
