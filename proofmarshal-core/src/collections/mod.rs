//! Merkelized data structures: trees, ranges, and supporting types.
//!
//! This module provides the core collection types for building authenticated data structures.
//! All collections are generic over the pointer type `P` (storage backend) and digest type `D`.

/// Tree height types and arithmetic.
pub mod height;

/// Tree length types (including `NonZeroLength` and `InnerLength`) and arithmetic.
pub mod length;

pub(crate) mod raw;

/// Single value leaf nodes in Merkle trees.
pub mod leaf;

/// Perfect binary Merkle trees that hold exactly 2^n items.
pub mod perfecttree;

/// Merkle Mountain Ranges: the authenticated equivalent of a `Vec`.
pub mod mmr;

/// Merkle inclusion proofs for PerfectTree and MMR.
pub mod proof;
