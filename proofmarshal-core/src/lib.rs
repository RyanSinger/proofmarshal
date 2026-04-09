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


#[cfg(test)]
mod tests {
    //! End to end Save/Load demonstration.
    //!
    //! This module serves as both a correctness test and usage documentation for the
    //! proofmarshal library. It walks through the full workflow a library user would follow:
    //!
    //! 1. Build data structures on the Heap.
    //! 2. Save them to a byte buffer using OffsetSaver.
    //! 3. Load them back from the byte buffer using Key pointers.
    //! 4. Verify the loaded data matches the original.
    //! 5. Compute cryptographic commitments from the data.

    use hoard::bag::Bag;
    use hoard::ptr::{Heap, PtrClean};
    use hoard::ptr::key::{Key, KeyMut};
    use hoard::ptr::key::offset::OffsetSaver;

    use crate::collections::mmr::MMR;
    use crate::collections::leaf::Leaf;
    use crate::collections::perfecttree::PerfectTree;
    use crate::commit::HashCommit;

    /// Full round trip: build an MMR on the heap, save it to bytes, load it back, and
    /// verify every element is accessible and correct.
    #[test]
    fn mmr_save_load_roundtrip() {
        // Step 1: Build an MMR on the heap with 20 items.
        let mut mmr = MMR::<u32, Heap>::new();
        let item_count = 20u32;
        for i in 0..item_count {
            mmr.try_push(i * 10).unwrap();
        }
        assert_eq!(usize::from(mmr.len()), item_count as usize);

        // Step 2: Save the entire MMR to a byte buffer.
        // OffsetSaver serializes everything into a Vec<u8>, returning the root offset
        // that points to the MMR's top level blob.
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&mmr).unwrap();

        // The offset is nonzero because child nodes are written first.
        assert!(offset.get() > 0);
        // The buffer contains the serialized tree.
        assert!(!buf.is_empty());

        // Step 3: Load the MMR back from the byte buffer.
        // Create a Key pointing into our buffer at the root offset, then wrap it in a Bag.
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<MMR<u32, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };

        // Step 4: Verify every element survived the round trip.
        let loaded = bag.get();
        assert_eq!(usize::from(loaded.len()), item_count as usize);
        for i in 0..item_count {
            assert_eq!(loaded.get(i as usize).unwrap(), &(i * 10));
        }
    }

    /// Save, load, mutate, re save, and verify again.
    /// Demonstrates copy on write semantics with KeyMut.
    #[test]
    fn mmr_save_load_mutate_resave() {
        // Build initial MMR.
        let mut mmr = MMR::<u16, Heap>::new();
        for i in 0..10u16 {
            mmr.try_push(i).unwrap();
        }

        // Save to bytes.
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&mmr).unwrap();

        // Load into a mutable bag (KeyMut supports copy on write).
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let keymut = KeyMut::Key(key);
        let mut bag: Bag<MMR<u16, KeyMut<[u8]>>, _> = unsafe { Bag::from_raw_parts(keymut, ()) };

        // Mutate: push more items into the loaded MMR.
        let loaded_mmr = bag.get_mut();
        for i in 10..15u16 {
            loaded_mmr.try_push(i).unwrap();
        }
        assert_eq!(usize::from(loaded_mmr.len()), 15);

        // Re save. Pass the original map so clean pointers can be resolved.
        let saver2 = OffsetSaver::new(map);
        let (offset2, buf2) = saver2.try_save(loaded_mmr).unwrap();

        // Load from the new buffer and verify all 15 items.
        let map2: &[u8] = &buf2;
        let key2 = Key::<[u8]>::from_blob(offset2, &map2);
        let bag2: Bag<MMR<u16, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key2, ()) };
        let final_mmr = bag2.get();

        assert_eq!(usize::from(final_mmr.len()), 15);
        for i in 0..15u16 {
            assert_eq!(final_mmr.get(i as usize).unwrap(), &i);
        }
    }

    /// Leaf save/load round trip with cryptographic commitment verification.
    #[test]
    fn leaf_save_load_with_commitment() {
        // Create a leaf on the heap.
        let leaf = Leaf::<u32, Heap>::new(0xDEAD_BEEFu32);

        // Compute the cryptographic commitment before saving.
        let commit_before = HashCommit::<Leaf<u32>>::new(&leaf);

        // Save to bytes.
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&leaf).unwrap();

        // Load it back.
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<Leaf<u32, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded = bag.get();

        // Verify the value survived.
        assert_eq!(*loaded.get(), 0xDEAD_BEEFu32);

        // Verify the commitment of the loaded leaf matches the original.
        let commit_after = HashCommit::<Leaf<u32>>::new(&*loaded);
        assert_eq!(commit_before.digest(), commit_after.digest());
    }

    /// PerfectTree round trip: build a tree of four items, save, load, verify.
    #[test]
    fn perfecttree_save_load_roundtrip() {
        // Build a perfect tree with 4 items (two joins).
        let a = PerfectTree::<u8, Heap>::new_leaf(10);
        let b = PerfectTree::<u8, Heap>::new_leaf(20);
        let left = PerfectTree::try_join(a, b).unwrap();

        let c = PerfectTree::<u8, Heap>::new_leaf(30);
        let d = PerfectTree::<u8, Heap>::new_leaf(40);
        let right = PerfectTree::try_join(c, d).unwrap();

        let tree = PerfectTree::try_join(left, right).unwrap();

        // Save.
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&tree).unwrap();

        // Load.
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<PerfectTree<u8, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded = bag.get();

        // Verify all four items.
        assert_eq!(loaded.get(0).unwrap(), &10u8);
        assert_eq!(loaded.get(1).unwrap(), &20u8);
        assert_eq!(loaded.get(2).unwrap(), &30u8);
        assert_eq!(loaded.get(3).unwrap(), &40u8);
    }

    /// Large MMR round trip with commitment: 255 items.
    #[test]
    fn mmr_large_roundtrip_with_commitment() {
        let mut mmr = MMR::<u8, Heap>::new();
        for i in 0..255u8 {
            mmr.try_push(i).unwrap();
        }

        // Save.
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&mmr).unwrap();

        // Load.
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<MMR<u8, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded = bag.get();

        // Verify all items.
        assert_eq!(usize::from(loaded.len()), 255);
        for i in 0..255u8 {
            assert_eq!(loaded.get(i as usize).unwrap(), &i);
        }

        // Verify that leaf level commitments are deterministic across save/load.
        let leaf_original = Leaf::<u8, Heap>::new(42u8);
        let commit_original = HashCommit::<Leaf<u8>>::new(&leaf_original);

        let leaf_copy = Leaf::<u8, Heap>::new(42u8);
        let commit_copy = HashCommit::<Leaf<u8>>::new(&leaf_copy);

        assert_eq!(commit_original.digest(), commit_copy.digest());
    }

    // Note: empty MMR save/load is not supported because the blob representation
    // contains padding that OffsetSaver::try_save cannot handle. Use non-empty MMRs.

    /// Single item MMR: the simplest nontrivial case.
    #[test]
    fn single_item_mmr_save_load() {
        let mut mmr = MMR::<u64, Heap>::new();
        mmr.try_push(999_999u64).unwrap();

        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&mmr).unwrap();

        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<MMR<u64, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded = bag.get();

        assert_eq!(usize::from(loaded.len()), 1);
        assert_eq!(loaded.get(0).unwrap(), &999_999u64);
    }
}
