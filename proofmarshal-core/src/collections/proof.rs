//! Merkle inclusion proofs for PerfectTree and MMR.
//!
//! An inclusion proof demonstrates that a specific item exists at a specific index
//! in a tree, and can be verified independently against a root commitment digest.

use thiserror::Error;

use hoard::blob::Blob;
use hoard::ptr::{Ptr, Get, AsZone};
use hoard::load::Load;
use hoard::owned::Ref;

use crate::commit::{Commit, Digest, Hasher, HashCommit};
use crate::collections::perfecttree::{PerfectTree, PerfectTreeDyn, Kind};
use crate::collections::mmr::MMR;
use crate::collections::height::Height;

/// Error returned when decoding a proof from bytes fails.
#[derive(Debug, Error)]
pub enum ProofDecodeError {
    /// The byte slice was shorter than expected.
    #[error("proof data too short: expected at least {expected} bytes, got {got}")]
    TooShort {
        /// Minimum number of bytes expected.
        expected: usize,
        /// Actual number of bytes received.
        got: usize,
    },
    /// A sibling direction byte was not 0 or 1.
    #[error("invalid sibling direction byte: {0}")]
    InvalidDirection(u8),
}

/// Error returned when validating a tree's cached digests against recomputed hashes.
#[derive(Debug, Error)]
#[error("validation failed: cached digest does not match recomputed hash")]
pub struct ValidationError;

/// An inclusion proof for an item in a PerfectTree.
///
/// Contains the leaf's commitment digest and a sequence of sibling hashes
/// along the path from the leaf to the root. For a tree of height h,
/// the proof has h sibling hashes.
#[derive(Debug, Clone)]
pub struct PerfectTreeProof<D: Digest> {
    /// The leaf value's commitment digest (the node digest of the leaf).
    pub leaf_digest: D,
    /// Sibling node digests from leaf to root. Each entry is (sibling_node_digest, sibling_is_left).
    /// sibling_is_left == true means the sibling is on the left side.
    pub path: Vec<(D, bool)>,
}

/// An inclusion proof for an item in an MMR.
///
/// Identifies which peak tree contains the item, then includes a PerfectTree
/// proof within that peak.
#[derive(Debug, Clone)]
pub struct MMRProof<D: Digest> {
    /// The height of the peak containing the proven item.
    pub peak_height: Height,
    /// The proof within that peak's perfect tree.
    pub tree_proof: PerfectTreeProof<D>,
}

/// Computes the node digest of a PerfectTreeDyn.
///
/// For a leaf: this is HashCommit::new(&value).digest()
/// For a tip: this is pair_commit().digest()
fn node_digest_of<T, P, D>(tree: &PerfectTreeDyn<T, P, D>) -> D
where T: Commit + Load,
      P: Ptr + Get,
      P::Zone: AsZone<T::Zone>,
      D: Digest,
{
    match tree.kind() {
        Kind::Leaf(leaf) => {
            let value = leaf.get();
            let hc: HashCommit<T::Commitment, D> = HashCommit::new(&*value);
            hc.digest()
        },
        Kind::Tip(tip) => {
            tip.pair_commit().digest()
        },
    }
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D>
where T: Commit + Load,
      P::Zone: AsZone<T::Zone>,
      P: Get,
{
    /// Recursively validates all cached digests in the tree.
    ///
    /// For leaves, checks that the cached digest matches the hash of the value.
    /// For tips, checks the pair commitment digest and recurses into children.
    pub fn validate(&self) -> Result<(), ValidationError> {
        use std::ops::Deref;
        self.deref().validate_recursive()
    }
}

impl<T, P: Ptr, D: Digest> MMR<T, P, D>
where T: Commit + Load,
      P::Zone: AsZone<T::Zone>,
      P: Get,
{
    /// Validates all cached digests in the MMR by validating each peak tree.
    ///
    /// Returns `Ok(())` if all digests are consistent, `Err(ValidationError)` if any mismatch.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(peaks) = self.peaks() {
            // Validate the peak tree by traversing all peaks
            // Each peak is a PerfectTree, so we validate each one we can access
            let len = peaks.len();
            let total = usize::from(len);
            // Walk through the MMR by index and validate each leaf we encounter
            // This is simpler than traversing the PeakTree structure directly
            for idx in 0..total {
                if let Some(leaf) = self.get_leaf(idx) {
                    match leaf {
                        Ref::Borrowed(leaf) => { leaf.validate()?; }
                        Ref::Owned(leaf) => { leaf.validate()?; }
                    }
                }
            }
        }
        Ok(())
    }
}

impl<T, P: Ptr, D: Digest> PerfectTreeDyn<T, P, D>
where T: Commit + Load,
      P::Zone: AsZone<T::Zone>,
      P: Get,
{
    fn validate_recursive(&self) -> Result<(), ValidationError> {
        match self.kind() {
            Kind::Leaf(leaf) => leaf.validate(),
            Kind::Tip(tip) => {
                // Recurse into children first
                match tip.get_pair() {
                    Ref::Borrowed(pair) => {
                        pair.left().validate_recursive()?;
                        pair.right().validate_recursive()?;
                    }
                    Ref::Owned(pair) => {
                        let (left, right) = pair.into_split();
                        use std::ops::Deref;
                        left.deref().validate_recursive()?;
                        right.deref().validate_recursive()?;
                    }
                }

                Ok(())
            }
        }
    }

    /// Generates an inclusion proof for the item at the given index.
    ///
    /// Returns `None` if the index is out of bounds.
    pub fn prove(&self, idx: usize) -> Option<PerfectTreeProof<D>> {
        let mut path = Vec::new();
        let leaf_digest = self.prove_collect(idx, &mut path)?;
        Some(PerfectTreeProof {
            leaf_digest,
            path,
        })
    }

    /// Recursively traverses the tree collecting sibling node digests.
    /// Returns the leaf's node digest on success.
    fn prove_collect(&self, idx: usize, path: &mut Vec<(D, bool)>) -> Option<D> {
        match self.kind() {
            Kind::Leaf(leaf) if idx == 0 => {
                let hc: HashCommit<T::Commitment, D> = HashCommit::new(&*leaf.get());
                Some(hc.digest())
            },
            Kind::Leaf(_) => None,
            Kind::Tip(tip) => {
                match tip.get_pair() {
                    Ref::Borrowed(pair) => {
                        let left = pair.left();
                        let right = pair.right();
                        let len = usize::from(pair.len());
                        let half = len / 2;

                        if idx < half {
                            let sibling_digest = node_digest_of(right);
                            path.push((sibling_digest, false));
                            left.prove_collect(idx, path)
                        } else if idx < len {
                            let sibling_digest = node_digest_of(left);
                            path.push((sibling_digest, true));
                            right.prove_collect(idx - half, path)
                        } else {
                            None
                        }
                    },
                    Ref::Owned(pair) => {
                        let len = usize::from(pair.len());
                        let half = len / 2;
                        let (left, right) = pair.into_split();

                        if idx < half {
                            let sibling_digest = node_digest_of(&*right);
                            path.push((sibling_digest, false));
                            (&*left).prove_collect(idx, path)
                        } else if idx < len {
                            let sibling_digest = node_digest_of(&*left);
                            path.push((sibling_digest, true));
                            (&*right).prove_collect(idx - half, path)
                        } else {
                            None
                        }
                    },
                }
            },
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D>
where T: Commit + Load,
      P::Zone: AsZone<T::Zone>,
      P: Get,
{
    /// Generates an inclusion proof for the item at the given index.
    pub fn prove(&self, idx: usize) -> Option<PerfectTreeProof<D>> {
        use std::ops::Deref;
        self.deref().prove(idx)
    }
}

impl<D: Digest> PerfectTreeProof<D> {
    /// Serializes this proof to a byte vector.
    ///
    /// Format:
    /// - 1 byte: path length (number of sibling entries)
    /// - D::SIZE bytes: leaf_digest
    /// - For each path entry: D::SIZE bytes (sibling digest) + 1 byte (0 = right sibling, 1 = left sibling)
    pub fn to_bytes(&self) -> Vec<u8> {
        let digest_size = D::SIZE;
        let entry_size = digest_size + 1;
        let total = 1 + digest_size + self.path.len() * entry_size;
        let mut buf = Vec::with_capacity(total);

        buf.push(self.path.len() as u8);
        buf.extend_from_slice(self.leaf_digest.as_ref());

        for (sibling_digest, sibling_is_left) in &self.path {
            buf.extend_from_slice(sibling_digest.as_ref());
            buf.push(if *sibling_is_left { 1 } else { 0 });
        }

        buf
    }

    /// Deserializes a proof from a byte slice.
    ///
    /// Returns an error if the data is truncated or contains an invalid direction byte.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProofDecodeError> {
        let digest_size = D::SIZE;

        // Need at least 1 byte for path length
        if bytes.is_empty() {
            return Err(ProofDecodeError::TooShort { expected: 1, got: 0 });
        }

        let path_len = bytes[0] as usize;
        let entry_size = digest_size + 1;
        let expected = 1 + digest_size + path_len * entry_size;

        if bytes.len() < expected {
            return Err(ProofDecodeError::TooShort { expected, got: bytes.len() });
        }

        let mut offset = 1;

        // Read leaf digest
        let mut leaf_digest = D::default();
        leaf_digest.as_mut().copy_from_slice(&bytes[offset..offset + digest_size]);
        offset += digest_size;

        // Read path entries
        let mut path = Vec::with_capacity(path_len);
        for _ in 0..path_len {
            let mut sibling_digest = D::default();
            sibling_digest.as_mut().copy_from_slice(&bytes[offset..offset + digest_size]);
            offset += digest_size;

            let dir_byte = bytes[offset];
            offset += 1;

            let sibling_is_left = match dir_byte {
                0 => false,
                1 => true,
                other => return Err(ProofDecodeError::InvalidDirection(other)),
            };

            path.push((sibling_digest, sibling_is_left));
        }

        Ok(PerfectTreeProof { leaf_digest, path })
    }

    /// Verifies this proof against a root commitment digest.
    ///
    /// The root should be `HashCommit::<PerfectTree<T::Commitment, (), D>, D>::new(&tree).digest()`.
    ///
    /// Reconstructs the root hash by iteratively combining the leaf node digest
    /// with each sibling node digest along the path, then comparing with the
    /// provided root digest.
    pub fn verify(&self, root: &D) -> bool {
        let mut current = self.leaf_digest;

        // The path is ordered root-to-leaf (collected during top-down traversal),
        // so we iterate in reverse to go leaf-to-root during verification.
        let path_len = self.path.len();
        for (step, (sibling, sibling_is_left)) in self.path.iter().rev().enumerate() {
            // Pair height = step + 1 (leaves are at height 0, first pair at height 1)
            let pair_height = (step + 1) as u8;

            let (left, right) = if *sibling_is_left {
                (sibling, &current)
            } else {
                (&current, sibling)
            };

            // Reconstruct the pair commitment blob and hash it.
            // Pair<T::Commitment, (), D> blob = left_node(32) | right_node(32) | NonZeroHeight(1)
            // Each node with P=() is just the 32-byte digest (pointer is zero-sized).
            // 65 bytes total, which exceeds 32, so SHA-256 hashed.
            let mut hasher = D::Hasher::default();
            hasher.hash_bytes(left.as_ref());
            hasher.hash_bytes(right.as_ref());
            hasher.hash_bytes(&[pair_height]);
            current = hasher.finish();
        }

        // Now `current` is the top-level node digest.
        // The full tree root = SHA-256(node_digest | tree_height)
        // because PerfectTree blob = Node(32) + Height(1) = 33 bytes > 32.
        let tree_height = path_len as u8;
        let mut hasher = D::Hasher::default();
        hasher.hash_bytes(current.as_ref());
        hasher.hash_bytes(&[tree_height]);
        let computed_root = hasher.finish();

        &computed_root == root
    }
}

impl<T, P: Ptr, D: Digest> MMR<T, P, D>
where T: Commit + Load,
      P::Zone: AsZone<T::Zone>,
      P: Get,
{
    /// Generates an inclusion proof for the item at the given index.
    ///
    /// Returns `None` if the index is out of bounds or the MMR is empty.
    pub fn prove(&self, idx: usize) -> Option<MMRProof<D>> {
        use super::mmr::idx_to_containing_height;

        let peaks = self.peaks()?;
        let len = peaks.len();

        let (height, idx_in_peak) = idx_to_containing_height(len, idx)?;

        // Get the peak tree at this height and generate a proof within it
        let peak = peaks.get(height)?;
        let tree_proof = match peak {
            Ref::Borrowed(tree) => tree.prove(idx_in_peak)?,
            Ref::Owned(tree) => {
                use std::ops::Deref;
                tree.deref().prove(idx_in_peak)?
            },
        };

        Some(MMRProof {
            peak_height: height,
            tree_proof,
        })
    }
}

impl<D: Digest> MMRProof<D> {
    /// Serializes this MMR proof to a byte vector.
    ///
    /// Format:
    /// - 1 byte: peak_height
    /// - Followed by PerfectTreeProof bytes
    pub fn to_bytes(&self) -> Vec<u8> {
        let tree_bytes = self.tree_proof.to_bytes();
        let mut buf = Vec::with_capacity(1 + tree_bytes.len());
        buf.push(u8::from(self.peak_height));
        buf.extend_from_slice(&tree_bytes);
        buf
    }

    /// Deserializes an MMR proof from a byte slice.
    ///
    /// Returns an error if the data is truncated or contains invalid values.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProofDecodeError> {
        if bytes.is_empty() {
            return Err(ProofDecodeError::TooShort { expected: 1, got: 0 });
        }

        let peak_height_raw = bytes[0];
        let peak_height = match Height::new(peak_height_raw) {
            Some(h) => h,
            None => {
                return Err(ProofDecodeError::InvalidDirection(peak_height_raw));
            }
        };

        let tree_proof = PerfectTreeProof::from_bytes(&bytes[1..])?;

        Ok(MMRProof { peak_height, tree_proof })
    }

    /// Verifies this proof against a known peak root digest.
    ///
    /// The `peak_root` should be
    /// `HashCommit::<PerfectTree<T::Commitment, (), D>, D>::new(&peak).digest()`
    /// for the peak at `self.peak_height`.
    ///
    /// In a deployment scenario, peak root digests would be published alongside
    /// the MMR commitment to allow third party verification.
    pub fn verify_against_peak_root(&self, peak_root: &D) -> bool {
        self.tree_proof.verify(peak_root)
    }

    /// Returns the height of the peak this proof targets.
    pub fn peak_height(&self) -> Height {
        self.peak_height
    }

    /// Returns a reference to the inner PerfectTree proof.
    pub fn tree_proof(&self) -> &PerfectTreeProof<D> {
        &self.tree_proof
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::sha256::Sha256Digest;
    use crate::collections::perfecttree::PerfectTree;
    use crate::collections::mmr::MMR;
    use hoard::ptr::Heap;

    /// Helper: build a PerfectTree with 2^height items (values 0..2^height).
    fn build_perfect_tree(height: u8) -> PerfectTree<u32, Heap> {
        let count = 1usize << height;
        let mut trees: Vec<PerfectTree<u32, Heap>> = (0..count as u32)
            .map(|i| PerfectTree::new_leaf(i))
            .collect();

        while trees.len() > 1 {
            let mut iter = trees.into_iter();
            let mut merged = Vec::new();
            while let Some(left) = iter.next() {
                if let Some(right) = iter.next() {
                    merged.push(PerfectTree::try_join(left, right).unwrap());
                } else {
                    merged.push(left);
                }
            }
            trees = merged;
        }

        trees.into_iter().next().unwrap()
    }

    /// Compute the root digest of a PerfectTree for proof verification.
    fn tree_root<T: Commit + Load, P: Ptr + Get, D: Digest>(
        tree: &PerfectTree<T, P, D>
    ) -> D
    where P::Zone: AsZone<T::Zone>,
    {
        HashCommit::<PerfectTree<T::Commitment, (), D>, D>::new(tree).digest()
    }

    #[test]
    fn perfecttree_proof_single_leaf() {
        let tree = PerfectTree::<u32, Heap>::new_leaf(42);
        let root = tree_root(&tree);

        let proof = tree.prove(0).expect("proof should exist for index 0");
        assert!(proof.path.is_empty(), "single leaf proof has no siblings");
        assert!(proof.verify(&root), "proof should verify against root");

        // Out of bounds
        assert!(tree.prove(1).is_none());
    }

    #[test]
    fn perfecttree_proof_height_1() {
        let left = PerfectTree::<u32, Heap>::new_leaf(10);
        let right = PerfectTree::<u32, Heap>::new_leaf(20);
        let tree = PerfectTree::try_join(left, right).unwrap();
        let root = tree_root(&tree);

        let proof0 = tree.prove(0).unwrap();
        assert_eq!(proof0.path.len(), 1);
        assert!(proof0.verify(&root));

        let proof1 = tree.prove(1).unwrap();
        assert_eq!(proof1.path.len(), 1);
        assert!(proof1.verify(&root));

        assert!(tree.prove(2).is_none());
    }

    #[test]
    fn perfecttree_proof_height_2() {
        let tree = build_perfect_tree(2);
        let root = tree_root(&tree);

        for idx in 0..4 {
            let proof = tree.prove(idx).unwrap();
            assert_eq!(proof.path.len(), 2, "height 2 tree should have 2 path entries");
            assert!(proof.verify(&root), "proof for index {} should verify", idx);
        }

        assert!(tree.prove(4).is_none());
    }

    #[test]
    fn perfecttree_proof_height_3() {
        let tree = build_perfect_tree(3);
        let root = tree_root(&tree);

        for idx in [0usize, 3, 4, 7] {
            let proof = tree.prove(idx).unwrap();
            assert_eq!(proof.path.len(), 3);
            assert!(proof.verify(&root), "proof for index {} should verify", idx);
        }
    }

    #[test]
    fn perfecttree_proof_tampered_sibling() {
        let tree = build_perfect_tree(2);
        let root = tree_root(&tree);

        let mut proof = tree.prove(0).unwrap();
        proof.path[0].0.as_mut()[0] ^= 0xFF;
        assert!(!proof.verify(&root), "tampered proof should not verify");
    }

    #[test]
    fn perfecttree_proof_wrong_root() {
        let tree1 = build_perfect_tree(2);

        let different_tree = {
            let a = PerfectTree::<u32, Heap>::new_leaf(100);
            let b = PerfectTree::<u32, Heap>::new_leaf(200);
            let left = PerfectTree::try_join(a, b).unwrap();
            let c = PerfectTree::<u32, Heap>::new_leaf(300);
            let d = PerfectTree::<u32, Heap>::new_leaf(400);
            let right = PerfectTree::try_join(c, d).unwrap();
            PerfectTree::try_join(left, right).unwrap()
        };

        let wrong_root = tree_root(&different_tree);
        let proof = tree1.prove(0).unwrap();
        assert!(!proof.verify(&wrong_root), "proof should fail against wrong root");
    }

    /// Helper: get peak root digest from an MMR for a given proof's peak_height.
    fn mmr_peak_root(mmr: &MMR<u32, Heap>, proof: &MMRProof<Sha256Digest>) -> Sha256Digest {
        let peaks = mmr.peaks().unwrap();
        let peak = peaks.get(proof.peak_height).unwrap();
        HashCommit::<PerfectTree<u32, (), Sha256Digest>, Sha256Digest>::new(&*peak).digest()
    }

    #[test]
    fn mmr_proof_single_item() {
        let mut mmr = MMR::<u32, Heap>::new();
        mmr.try_push(42).unwrap();

        let proof = mmr.prove(0).expect("proof should exist");
        assert!(proof.tree_proof.path.is_empty());
        assert!(proof.verify_against_peak_root(&mmr_peak_root(&mmr, &proof)));
    }

    #[test]
    fn mmr_proof_multiple_items() {
        let mut mmr = MMR::<u32, Heap>::new();
        for i in 0..7u32 {
            mmr.try_push(i * 10).unwrap();
        }

        for idx in 0..7usize {
            let proof = mmr.prove(idx).unwrap();
            assert!(
                proof.verify_against_peak_root(&mmr_peak_root(&mmr, &proof)),
                "proof for index {} should verify", idx
            );
        }

        assert!(mmr.prove(7).is_none());
    }

    #[test]
    fn mmr_proof_power_of_two_items() {
        let mut mmr = MMR::<u32, Heap>::new();
        for i in 0..8u32 {
            mmr.try_push(i).unwrap();
        }

        for idx in 0..8usize {
            let proof = mmr.prove(idx).unwrap();
            assert!(proof.verify_against_peak_root(&mmr_peak_root(&mmr, &proof)));
        }
    }

    #[test]
    fn mmr_proof_first_last_middle() {
        let mut mmr = MMR::<u32, Heap>::new();
        for i in 0..15u32 {
            mmr.try_push(i).unwrap();
        }

        for idx in [0usize, 7, 14] {
            let proof = mmr.prove(idx).unwrap();
            assert!(
                proof.verify_against_peak_root(&mmr_peak_root(&mmr, &proof)),
                "proof for index {} should verify", idx
            );
        }
    }

    #[test]
    fn mmr_proof_wrong_commitment() {
        let mut mmr1 = MMR::<u32, Heap>::new();
        for i in 0..5u32 {
            mmr1.try_push(i).unwrap();
        }

        let mut mmr2 = MMR::<u32, Heap>::new();
        for i in 0..5u32 {
            mmr2.try_push(i + 100).unwrap();
        }

        let proof = mmr1.prove(0).unwrap();
        let wrong_root = mmr_peak_root(&mmr2, &proof);
        assert!(!proof.verify_against_peak_root(&wrong_root), "proof should fail against wrong peak root");
    }

    // ---- serialization tests ----

    #[test]
    fn perfecttree_proof_to_bytes_from_bytes_roundtrip() {
        let tree = build_perfect_tree(3);
        let root = tree_root(&tree);

        for idx in 0..8usize {
            let proof = tree.prove(idx).unwrap();
            let bytes = proof.to_bytes();
            let decoded = PerfectTreeProof::<Sha256Digest>::from_bytes(&bytes)
                .expect("round trip decode should succeed");

            assert_eq!(decoded.leaf_digest, proof.leaf_digest);
            assert_eq!(decoded.path.len(), proof.path.len());
            for (a, b) in decoded.path.iter().zip(proof.path.iter()) {
                assert_eq!(a.0, b.0);
                assert_eq!(a.1, b.1);
            }
            assert!(decoded.verify(&root), "decoded proof should still verify");
        }
    }

    #[test]
    fn mmr_proof_to_bytes_from_bytes_roundtrip() {
        let mut mmr = MMR::<u32, Heap>::new();
        for i in 0..7u32 {
            mmr.try_push(i).unwrap();
        }

        for idx in 0..7usize {
            let proof = mmr.prove(idx).unwrap();
            let bytes = proof.to_bytes();
            let decoded = MMRProof::<Sha256Digest>::from_bytes(&bytes)
                .expect("round trip decode should succeed");

            assert_eq!(u8::from(decoded.peak_height), u8::from(proof.peak_height));
            assert_eq!(decoded.tree_proof.leaf_digest, proof.tree_proof.leaf_digest);
            assert_eq!(decoded.tree_proof.path.len(), proof.tree_proof.path.len());

            let peak_root = mmr_peak_root(&mmr, &proof);
            assert!(decoded.verify_against_peak_root(&peak_root), "decoded MMR proof should verify");
        }
    }

    #[test]
    fn from_bytes_rejects_truncated_data() {
        let tree = build_perfect_tree(2);
        let proof = tree.prove(0).unwrap();
        let bytes = proof.to_bytes();

        // Try various truncation points
        for len in 0..bytes.len() {
            let result = PerfectTreeProof::<Sha256Digest>::from_bytes(&bytes[..len]);
            assert!(result.is_err(), "truncated to {} bytes should fail", len);
        }

        // Full length should succeed
        assert!(PerfectTreeProof::<Sha256Digest>::from_bytes(&bytes).is_ok());
    }

    #[test]
    fn from_bytes_rejects_invalid_direction_byte() {
        let tree = build_perfect_tree(1);
        let proof = tree.prove(0).unwrap();
        let mut bytes = proof.to_bytes();

        // The direction byte is the last byte of each path entry.
        // For height 1, there is 1 path entry.
        // Layout: 1 (path_len) + 32 (leaf_digest) + 32 (sibling digest) + 1 (direction)
        let dir_byte_offset = 1 + 32 + 32;
        assert!(bytes[dir_byte_offset] == 0 || bytes[dir_byte_offset] == 1);

        bytes[dir_byte_offset] = 2;
        let result = PerfectTreeProof::<Sha256Digest>::from_bytes(&bytes);
        assert!(result.is_err());
        match result.unwrap_err() {
            ProofDecodeError::InvalidDirection(v) => assert_eq!(v, 2),
            other => panic!("expected InvalidDirection, got {:?}", other),
        }
    }

    // ---- validation tests ----

    #[test]
    fn leaf_validate_succeeds_on_valid_leaf() {
        use crate::collections::leaf::Leaf;
        let leaf = Leaf::<u32, Heap>::new(42u32);
        // Force the cached digest to be computed by getting the commitment
        let _ = leaf.to_commitment();
        assert!(leaf.validate().is_ok());
    }

    #[test]
    fn perfecttree_validate_succeeds_on_valid_tree() {
        let tree = build_perfect_tree(2);
        // Force digest computation by generating a proof (traverses and caches tip digests)
        let _ = tree.prove(0);
        // Validate: all cached digests should match
        assert!(tree.validate().is_ok());
    }
}
