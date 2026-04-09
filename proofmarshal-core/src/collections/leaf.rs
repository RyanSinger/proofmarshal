//! Leaf nodes in trees.

use std::borrow::{Borrow, BorrowMut};
use std::marker::PhantomData;
use std::convert::TryFrom;
use std::error;
use std::fmt;
use std::mem::{self, ManuallyDrop};
use std::ptr;

use thiserror::Error;

use hoard::primitive::Primitive;
use hoard::blob::{Blob, BlobDyn, Bytes, BytesUninit};
use hoard::load::{MaybeValid, Load, LoadRef};
use hoard::save::{Save, SavePoll, Saver};
use hoard::ptr::{AsZone, Zone, Get, GetMut, Ptr, PtrClean, PtrBlob};
use hoard::pointee::Pointee;
use hoard::owned::{IntoOwned, Take, RefOwn, Ref};
use hoard::bag::Bag;

use crate::commit::{
    Commit,
    HashCommit,
    Digest,
    sha256::Sha256Digest,
};

use super::raw;
use super::proof::ValidationError;

/// Leaf node in a tree.
#[repr(transparent)]
pub struct Leaf<T, P: Ptr = (), D: Digest = Sha256Digest> {
    raw: ManuallyDrop<raw::Node<T, P, D>>,
}

impl<T, P: Ptr, D: Digest> Drop for Leaf<T, P, D> {
    fn drop(&mut self) {
        unsafe {
            self.raw.ptr.dealloc::<T>(())
        }
    }
}

impl<T: Commit, P: Ptr, D: Digest> Commit for Leaf<T, P, D> {
    type Commitment = Leaf<T::Commitment, (), D>;

    fn to_commitment(&self) -> Self::Commitment {
        let digest = self.value_commit().digest();
        let raw = raw::Node::new(Some(digest), ());
        unsafe { Leaf::from_raw(raw) }
    }
}

impl<T, P: Ptr, D: Digest> Leaf<T, P, D> {
    /// Creates a new leaf node containing the given value.
    pub fn new(value: T) -> Self
        where P: Default,
    {
        Self::new_unchecked(None, P::alloc(value))
    }
}

impl<T, P: Ptr, D: Digest> Leaf<T, P, D> {
    /// Creates a leaf from a pre-existing bag with an optional cached digest.
    pub fn new_unchecked(digest: Option<D>, bag: Bag<T, P>) -> Self {
        let (ptr, ()) = bag.into_raw_parts();
        let raw = raw::Node::new(digest, ptr);

        unsafe {
            Self::from_raw(raw)
        }
    }

    pub unsafe fn from_raw(raw: raw::Node<T, P, D>) -> Self {
        Self {
            raw: ManuallyDrop::new(raw),
        }
    }

    pub unsafe fn from_raw_node_ref(raw: &raw::Node<T, P, D>) -> &Self {
        &*(raw as *const _ as *const _)
    }

    pub unsafe fn from_raw_node_mut(raw: &mut raw::Node<T, P, D>) -> &mut Self {
        &mut *(raw as *mut _ as *mut _)
    }

    /// Consumes this leaf, returning the underlying raw node.
    pub fn into_raw(self) -> raw::Node<T, P, D> {
        let this = ManuallyDrop::new(self);
        unsafe {
            ptr::read(&*this.raw)
        }
    }

    /// Returns a hash commit to the `T` value, re-hashing if necessary.
    fn value_commit(&self) -> HashCommit<T::Commitment, D>
        where T: Commit
    {
        self.try_value_commit()
            .unwrap_or_else(|| self.calc_value_commit())
    }

    fn calc_value_commit(&self) -> HashCommit<T::Commitment, D>
        where T: Commit
    {
        let value = self.try_get_dirty()
                        .ok().expect("digest missing yet leaf value clean");
        let hash_commit = HashCommit::new(value);
        self.raw.set_digest(hash_commit.digest());
        hash_commit
    }

    /// Returns a hash commit to the `T` value, if available.
    fn try_value_commit(&self) -> Option<HashCommit<T::Commitment, D>>
        where T: Commit
    {
        self.raw.digest().map(HashCommit::from_digest)
    }
}

impl<T, P: Ptr, D: Digest> Leaf<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    /// Returns a reference to the leaf's value, loading from the zone if necessary.
    pub fn get(&self) -> Ref<T>
        where P: Get
    {
        unsafe {
            self.raw.get::<T>(T::sized_metadata())
                    .trust()
        }
    }

    /// Returns a mutable reference to the leaf's value, invalidating the cached digest.
    pub fn get_mut(&mut self) -> &mut T
        where P: GetMut
    {
        unsafe {
            self.raw.get_mut::<T>(T::sized_metadata())
                    .trust()
        }
    }

    /// Consumes this leaf and returns the owned value.
    pub fn take(self) -> T
        where P: Get
    {
        let raw = self.into_raw();
        unsafe {
            raw.take::<T>(T::sized_metadata())
               .trust()
        }
    }
}

impl<T, P: Ptr, D: Digest> Leaf<T, P, D>
where T: Commit + Load,
      P: Get,
      P::Zone: AsZone<T::Zone>,
{
    /// Validates that the cached digest (if any) matches the recomputed hash of the value.
    ///
    /// Returns `Ok(())` if no cached digest exists or if it matches.
    /// Returns `Err(ValidationError)` if the cached digest does not match.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(cached) = self.raw.digest() {
            let value = self.get();
            let recomputed: HashCommit<T::Commitment, D> = HashCommit::new(&*value);
            if cached != recomputed.digest() {
                return Err(ValidationError);
            }
        }
        Ok(())
    }
}

impl<T, P: Ptr, D: Digest> Leaf<T, P, D> {
    /// Tries to get a reference to the in memory (dirty) data.
    pub fn try_get_dirty(&self) -> Result<&T, P::Clean> {
        unsafe {
            self.raw.try_get_dirty(())
                    .map(MaybeValid::trust)
        }
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for Leaf<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Leaf")
            .field("digest", &self.raw.digest())
            .field("ptr", &self.try_get_dirty().map_err(P::from_clean))
            .finish()
    }
}

// ---- hoard impls ------

#[derive(Debug, Error)]
#[error("failed to decode leaf node: {0}")]
#[doc(hidden)]
pub struct DecodeLeafBytesError<Raw: error::Error>(Raw);

impl<T, P: PtrBlob, D: Digest> Blob for Leaf<T, P, D>
where T: Blob,
{
    const SIZE: usize = <raw::Node<T, P, D> as Blob>::SIZE;

    type DecodeBytesError = DecodeLeafBytesError<<raw::Node<T, P, D> as Blob>::DecodeBytesError>;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
            .write_field(&*self.raw)
            .done()
    }

    fn decode_bytes(blob: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let mut fields = blob.struct_fields();
        let raw = fields.trust_field().map_err(DecodeLeafBytesError)?;
        fields.assert_done();

        let this = unsafe { Self::from_raw(raw) };
        Ok(this.into())
    }
}

impl<T, P: Ptr, D: Digest> Load for Leaf<T, P, D>
where T: Load,
{
    type Blob = Leaf<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_maybe_valid(blob: MaybeValid<&Self::Blob>, zone: &Self::Zone) -> MaybeValid<Self> {
        let blob = blob.trust();
        let raw_ref = &*blob.raw;
        let raw = Load::load(raw_ref, zone);

        unsafe {
            Self::from_raw(raw)
        }.into()
    }
}

// ----- save impls ---------

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> Save<Q> for Leaf<T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type DstBlob = Leaf<T::DstBlob, Q, D>;
    type SavePoll = LeafSavePoll<Q, T, P, D>;

    fn init_save(&self) -> Self::SavePoll {
        LeafSavePoll {
            marker: PhantomData,
            digest: self.value_commit().digest(),
            state: match self.try_get_dirty() {
                Ok(dirty) => State::Dirty(dirty.init_save()),
                Err(p_clean) => State::Clean(p_clean),
            }
        }
    }
}

#[doc(hidden)]
pub struct LeafSavePoll<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> {
    marker: PhantomData<fn(T)>,
    digest: D,
    state: State<Q, T, P>,
}

#[derive(Debug)]
enum State<Q: PtrBlob, T: Save<Q>, P: Ptr> {
    Clean(P::Clean),
    Dirty(T::SavePoll),
    Done(Q),
}

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> LeafSavePoll<Q, T, P, D> {
    pub(crate) fn encode_raw_node_blob(&self) -> raw::Node<T::DstBlob, Q, D> {
        match self.state {
            State::Done(q_ptr) => raw::Node::new(Some(self.digest), q_ptr),
            State::Dirty(_) | State::Clean(_) => panic!(),
        }
    }
}

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> SavePoll for LeafSavePoll<Q, T, P, D>
where P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type SrcPtr = P::Clean;
    type DstPtr = Q;
    type DstBlob = Leaf<T::DstBlob, Q, D>;

    fn save_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        loop {
            self.state = match &mut self.state {
                State::Clean(p_clean) => {
                    match saver.save_ptr::<T>(*p_clean, ())? {
                        Ok(q_ptr) => State::Done(q_ptr),
                        Err(target_poll) => State::Dirty(target_poll),
                    }
                },
                State::Dirty(target_poll) => {
                    State::Done(saver.poll_ref(target_poll)?)
                },
                State::Done(_) => break Ok(()),
            }
        }
    }

    fn encode_blob(&self) -> Self::DstBlob {
        let raw = self.encode_raw_node_blob();
        unsafe { Leaf::from_raw(raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use hoard::{
        bag::Bag,
        ptr::{
            Heap,
            key::{
                Key, Map,
                offset::OffsetSaver,
            },
        },
    };

    #[test]
    fn save() {
        let n = 42u8;
        let leaf = Leaf::<u8, Heap>::new(n);

        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&leaf).unwrap();
        assert_eq!(offset, 1);
        assert_eq!(buf, vec![
            42,
            42, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0
        ]);
    }

    #[test]
    fn value_commit() {
        let n = 42u8;
        let n_hash_commit = HashCommit::new(&n);
        let mut leaf_n = Leaf::<u8, Heap>::new(n);

        assert!(leaf_n.try_value_commit().is_none());
        assert_eq!(leaf_n.value_commit(), n_hash_commit);
        assert_eq!(leaf_n.try_value_commit(), Some(n_hash_commit));
        assert_eq!(leaf_n.value_commit(), n_hash_commit);

        // Make sure the cached commitment is cleared on write
        let _ = leaf_n.get_mut();
        assert!(leaf_n.try_value_commit().is_none());

        // ...and recalculated properly...
        *leaf_n.get_mut() = 43;
        assert!(leaf_n.try_value_commit().is_none());
        assert_eq!(leaf_n.value_commit(), HashCommit::new(&43u8));
    }

    #[test]
    fn to_commitment() {
        let n = 42u8;
        let n_hash_commit = HashCommit::<u8>::new(&n);
        let leaf_n = Leaf::<u8, Heap>::new(n);
        let leaf_hash_commit = HashCommit::<Leaf<u8>>::new(&leaf_n);

        assert_eq!(n_hash_commit.digest(), leaf_hash_commit.digest())
    }

    #[test]
    fn leaf_get_returns_correct_value() {
        let leaf = Leaf::<u32, Heap>::new(999u32);
        let val = leaf.get();
        assert_eq!(*val, 999u32);
    }

    #[test]
    fn leaf_take_returns_owned_value() {
        let leaf = Leaf::<u16, Heap>::new(1234u16);
        let taken = leaf.take();
        assert_eq!(taken, 1234u16);
    }

    #[test]
    fn leaf_commit_deterministic() {
        let leaf_a = Leaf::<u32, Heap>::new(42u32);
        let leaf_b = Leaf::<u32, Heap>::new(42u32);
        let commit_a = HashCommit::<Leaf<u32>>::new(&leaf_a);
        let commit_b = HashCommit::<Leaf<u32>>::new(&leaf_b);
        assert_eq!(commit_a.digest(), commit_b.digest());
    }

    #[test]
    fn leaf_commit_differs_for_different_values() {
        let leaf_a = Leaf::<u32, Heap>::new(1u32);
        let leaf_b = Leaf::<u32, Heap>::new(2u32);
        let commit_a = HashCommit::<Leaf<u32>>::new(&leaf_a);
        let commit_b = HashCommit::<Leaf<u32>>::new(&leaf_b);
        assert_ne!(commit_a.digest(), commit_b.digest());
    }

    #[test]
    fn leaf_get_mut_and_re_commit() {
        let mut leaf = Leaf::<u8, Heap>::new(10u8);
        let commit_before = leaf.value_commit();

        *leaf.get_mut() = 20;
        let commit_after = leaf.value_commit();

        assert_ne!(commit_before.digest(), commit_after.digest());
        assert_eq!(*leaf.get(), 20u8);
    }

    #[test]
    fn leaf_save_roundtrip() {
        let leaf = Leaf::<u32, Heap>::new(0xCAFEu32);
        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&leaf).unwrap();

        // Verify we can load it back via Key
        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<Leaf<u32, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded_leaf = bag.get();
        assert_eq!(*loaded_leaf.get(), 0xCAFEu32);
    }
}
