# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Build Commands

This project requires **nightly Rust** (uses the `arbitrary_self_types` unstable feature). The `never_type` and `unwrap_infallible` features have been replaced with `std::convert::Infallible` and `.unwrap()` respectively.

```
cargo build                    # build all workspace crates
cargo test                     # run all tests
cargo test -p hoard            # test only the hoard crate
cargo test -p proofmarshal-core # test only proofmarshal-core
cargo test <test_name>         # run a single test by name
```

## Architecture

Proofmarshal is a framework for building authenticated (Merkle) data structures with a serialization layer that abstracts over storage backends. Two workspace crates:

### `hoard` (low level serialization and pointer abstraction)

Core traits:
- **`Blob` / `BlobDyn`**: Fixed size binary serialization. No alignment, just byte arrays. `Blob` for sized types, `BlobDyn` for unsized types where size is determined by pointer metadata.
- **`Load` / `LoadRef`**: Deserialization. `Load` has associated types `Blob`, `PtrClean`, and `Zone`. Key method is `load_maybe_valid()` which returns data wrapped in `MaybeValid<T>`.
- **`Save` / `SavePoll`**: Serialization via a polling mechanism.
- **`Ptr` / `PtrClean`**: Copy on write pointer traits. `PtrClean` means no deallocation needed.
- **`Zone`**: Abstracts storage backends (heap, disk, network).
- **`Pointee`**: Custom metadata for fat pointers.
- **`Primitive`**: Marker for `Copy` types with no internal pointers.

Key types:
- `MaybeValid<T>`: Wraps deserialized data that hasn't been validated yet. Can be "trusted" after validation.
- `Bag<T, P>`: Owns data behind a zone pointer (like `Box` but zone aware).
- `Heap`: Heap allocator zone implementation.
- `Key<M>`: Key based pointer for data lookup with offset support.
- `Ref<T>` / `RefOwn<T>`: Borrowed or owned references for sized/unsized types.

### `proofmarshal-core` (cryptographic data structures, depends on `hoard`)

Core traits:
- **`Commit` / `CommitRef`**: Types that produce canonical fixed size cryptographic commitments.
- **`Digest` / `Hasher`**: Cryptographic hash interfaces.

Collection types (all generic over pointer type `P` and digest type `D`):
- `Leaf<T, P, D>`: Single item Merkle tree.
- `PerfectTree<T, P, D>`: Perfect binary Merkle tree holding exactly 2^n items (enum of `Leaf` or `Tip`).
- `MMR<T, P, D>`: Merkle Mountain Range for dynamic length collections.
- `HashBag<T, P, D>`: `Bag` with a cached hash digest.
- `Pair<T, P, D>`: Inner nodes in trees.

## Key Design Patterns

- **MaybeValid pattern**: All deserialized data comes through `MaybeValid<T>` to enforce validation before use.
- **Zone abstraction**: Data structures are generic over their storage zone, enabling the same types to work with heap, disk, or network backed storage.
- **Generic over digest**: Collection types parameterized by digest algorithm (default: SHA-256 via `Sha256Digest`).
- All tests are inline `#[test]` within module files (no separate `tests/` directory).
