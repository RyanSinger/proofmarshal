//! Authenticated (Merkle) data structures built on the `hoard` serialization layer.
//!
//! This crate provides cryptographic commitment traits and concrete collection types
//! that produce verifiable Merkle proofs. All collections are generic over the pointer
//! type (storage backend) and digest algorithm.
//!
//! # Key Traits
//!
//! * [`Commit`](commit::Commit) / [`CommitRef`](commit::CommitRef): Produce canonical
//!   fixed size cryptographic commitments from values.
//! * [`Digest`](commit::Digest) / [`Hasher`](commit::Hasher): Cryptographic hash interfaces.
//!
//! # Collection Types
//!
//! * [`Leaf<T, P, D>`](collections::leaf::Leaf): Single item Merkle tree node.
//! * [`PerfectTree<T, P, D>`](collections::perfecttree::PerfectTree): Perfect binary Merkle tree
//!   holding exactly 2^n items.
//! * [`MMR<T, P, D>`](collections::mmr::MMR): Merkle Mountain Range for dynamic length collections.
//! * [`HashBag<T, P, D>`](hashbag::HashBag): A `Bag` with a cached hash digest.

#![feature(arbitrary_self_types)]
#![feature(never_type)]
#![feature(unwrap_infallible)]

/// Cryptographic commitment traits, digest types, and the SHA256 implementation.
pub mod commit;

/// A `Bag` wrapper that caches the cryptographic hash of its contents.
pub mod hashbag;

/// Merkelized collection types: `Leaf`, `PerfectTree`, and `MMR`.
pub mod collections;

/// Unchecked unreachable hint that panics in debug builds.
///
/// In debug mode this expands to `panic!()`. In release mode it expands to
/// `core::hint::unreachable_unchecked()`. This is used internally where invariants
/// have been proven but the compiler cannot verify them.
macro_rules! unreachable_unchecked {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) {
            panic!($($arg)*)
        } else {
            ::core::hint::unreachable_unchecked()
        }
    }
}
pub(crate) use unreachable_unchecked;
