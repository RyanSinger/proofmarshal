//! Perfect binary merkle trees containing exactly 2<sup>n</sup> items.

use std::marker::PhantomData;
use std::borrow::{Borrow, BorrowMut};
use std::fmt;
use std::error;
use std::mem::{self, ManuallyDrop};
use std::ops::{Deref, DerefMut};
use std::convert::{Infallible, TryFrom};
use std::ptr;

use thiserror::Error;

use hoard::primitive::Primitive;
use hoard::blob::{Blob, BlobDyn, Bytes, BytesUninit};
use hoard::load::{MaybeValid, Load, LoadRef};
use hoard::save::{Save, SavePoll, SaveRef, SaveRefPoll, Saver};
use hoard::ptr::{AsZone, Zone, Get, GetMut, Ptr, PtrClean, PtrBlob};
use hoard::pointee::Pointee;
use hoard::owned::{IntoOwned, Take, RefOwn, Ref};
use hoard::bag::Bag;

use crate::commit::{
    Commit, Digest,
    HashCommit,
    sha256::Sha256Digest,
};
use crate::unreachable_unchecked;

use super::height::*;
use super::length::*;
use super::raw;
use super::leaf::{Leaf, LeafSavePoll};

/// An inner node within a `Tip`.
#[repr(C)]
pub struct Pair<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Pair<T, P, D>>,
    height: NonZeroHeight,
}

/// Unsized `Pair`.
#[repr(C)]
pub struct PairDyn<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Pair<T, P, D>>,
    height: NonZeroHeightDyn,
}

/// A `PerfectTree`, known to contain more than one item (non-zero height).
///
/// A `Tip` owns exactly one `PairDyn`.
#[repr(C)]
pub struct Tip<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Node<T, P, D>>,
    height: NonZeroHeight,
}

/// Unsized `Tip`.
#[repr(C)]
pub struct TipDyn<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Node<T, P, D>>,
    height: NonZeroHeightDyn,
}

/// A merkle tree with exactly 2<sup>n</sup> items in it.
///
/// A `PerfectTree` is effectively an enum of a `Leaf` or a `Tip`.
#[repr(C)]
pub struct PerfectTree<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Node<T, P, D>>,
    height: Height,
}

/// Unsized `PerfectTree`, with the height stored in the pointer.
#[repr(C)]
pub struct PerfectTreeDyn<T, P: Ptr, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    raw: ManuallyDrop<raw::Node<T, P, D>>,
    height: HeightDyn,
}

/// Returned by `kind` and similar functions that return the type (leaf or tip) of a perfect tree.
#[derive(Debug)]
pub enum Kind<Leaf, Tip> {
    /// A single item leaf.
    Leaf(Leaf),

    /// The tip of a multiple item tree.
    Tip(Tip),
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D> {
    /// Joins two equal height trees into a single tree one level higher. Returns `Err` if the heights differ or maximum height is reached.
    pub fn try_join(left: PerfectTree<T, P, D>, right: PerfectTree<T, P, D>) -> Result<Self, (PerfectTree<T, P, D>, PerfectTree<T, P, D>)>
        where P: Default
    {
        let tip = Tip::try_join(left, right)?;
        Ok(Self::from(tip))
    }

    /// Creates a new single element tree (leaf).
    pub fn new_leaf(value: T) -> Self
        where P: Default
    {
        Self::from(Leaf::new(value))
    }
}

impl<T, P: Ptr, D: Digest> From<Leaf<T, P, D>> for PerfectTree<T, P, D> {
    fn from(leaf: Leaf<T, P, D>) -> Self {
        let raw = leaf.into_raw();
        unsafe {
            Self::from_raw_node(raw, Height::ZERO)
        }
    }
}

impl<T, P: Ptr, D: Digest> From<Tip<T, P, D>> for PerfectTree<T, P, D> {
    fn from(tip: Tip<T, P, D>) -> Self {
        let height = tip.height().into();
        let raw = tip.into_raw_node();
        unsafe {
            Self::from_raw_node(raw, height)
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D> {
    /// Consumes this tree and returns either a `Leaf` or a `Tip`, depending on height.
    pub fn into_kind(self) -> Kind<Leaf<T, P, D>, Tip<T, P, D>> {
        let height = self.height();
        let node = self.into_raw_node();

        if let Ok(height) = NonZeroHeight::try_from(height) {
            let tip = unsafe { Tip::from_raw_node(node, height) };
            Kind::Tip(tip)
        } else {
            let leaf = unsafe { Leaf::from_raw(node) };
            Kind::Leaf(leaf)
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    /// Consumes this tree and returns the owned item at the given index.
    pub fn into_get(self, idx: usize) -> Option<T>
        where P: Get
    {
        self.into_get_leaf(idx).map(|leaf| leaf.take())
    }

    pub fn into_get_leaf(self, idx: usize) -> Option<Leaf<T, P, D>>
        where P: Get
    {
        match self.into_kind() {
            Kind::Leaf(leaf) if idx == 0 => Some(leaf),
            Kind::Leaf(_) => None,
            Kind::Tip(tip) => tip.into_get_leaf(idx),
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTreeDyn<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    pub fn get(&self, idx: usize) -> Option<Ref<T>>
        where P: Get
    {
        self.get_leaf(idx).map(|leaf| {
            match leaf {
                Ref::Borrowed(leaf) => leaf.get(),
                Ref::Owned(leaf) => Ref::Owned(leaf.take()),
            }
        })
    }

    pub fn get_leaf(&self, idx: usize) -> Option<Ref<Leaf<T, P, D>>>
        where P: Get
    {
        match self.kind() {
            Kind::Leaf(leaf) if idx == 0 => Some(Ref::Borrowed(leaf)),
            Kind::Leaf(_) => None,
            Kind::Tip(tip) => tip.get_leaf(idx),
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTreeDyn<T, P, D> {
    /// Returns the height of this tree.
    pub fn height(&self) -> Height {
        self.height.to_height()
    }

    /// Returns the number of items in this tree.
    pub fn len(&self) -> NonZeroLength {
        NonZeroLength::from_height(self.height())
    }

    /// Returns the kind (leaf or tip) of this tree as borrowed references.
    pub fn kind(&self) -> Kind<&Leaf<T, P, D>, &TipDyn<T, P, D>> {
        if let Ok(height) = NonZeroHeight::try_from(self.height()) {
            let tip = unsafe { TipDyn::from_raw_node_ref(&self.raw, height) };
            Kind::Tip(tip)
        } else {
            let leaf = unsafe { Leaf::from_raw_node_ref(&self.raw) };
            Kind::Leaf(leaf)
        }
    }

    /// Returns the kind (leaf or tip) of this tree as mutable references.
    pub fn kind_mut(&mut self) -> Kind<&mut Leaf<T, P, D>, &mut TipDyn<T, P, D>> {
        if let Ok(height) = NonZeroHeight::try_from(self.height()) {
            let tip = unsafe { TipDyn::from_raw_node_mut(&mut self.raw, height) };
            Kind::Tip(tip)
        } else {
            let leaf = unsafe { Leaf::from_raw_node_mut(&mut self.raw) };
            Kind::Leaf(leaf)
        }
    }

}

impl<T, P: Ptr, D: Digest> Tip<T, P, D> {
    pub fn try_join(left: PerfectTree<T, P, D>, right: PerfectTree<T, P, D>) -> Result<Self, (PerfectTree<T, P, D>, PerfectTree<T, P, D>)>
        where P: Default
    {
        let pair = Pair::try_join(left, right)?;
        Ok(Self::new(pair))
    }

    pub fn new(pair: Pair<T, P, D>) -> Self
        where P: Default
    {
        Self::new_unchecked(None, P::alloc(pair))
    }

    pub fn new_unchecked(digest: Option<D>, pair: Bag<PairDyn<T, P, D>, P>) -> Self {
        let (ptr, height) = pair.into_raw_parts();
        let raw = raw::Node::new(digest, ptr);

        unsafe {
            Self::from_raw_node(raw, height)
        }
    }
}

impl<T, P: Ptr, D: Digest> Tip<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    pub fn into_get_leaf(self, idx: usize) -> Option<Leaf<T, P, D>>
        where P: Get
    {
        self.into_get_pair().into_get_leaf(idx)
    }

    pub fn into_get_pair(self) -> Pair<T, P, D>
        where P: Get
    {
        let height = self.height();
        let raw = self.into_raw_node();
        unsafe {
            raw.take::<PairDyn<T, P, D>>(height)
               .trust()
        }
    }
}

impl<T, P: Ptr, D: Digest> TipDyn<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    pub fn get_leaf(&self, idx: usize) -> Option<Ref<Leaf<T, P, D>>>
        where P: Get
    {
        match self.get_pair() {
            Ref::Borrowed(pair) => pair.get_leaf(idx),
            Ref::Owned(owned) => owned.into_get_leaf(idx)
                                      .map(Ref::Owned)
        }
    }

    pub fn get_pair(&self) -> Ref<PairDyn<T, P, D>>
        where P: Get
    {
        unsafe {
            self.raw.get::<PairDyn<T, P, D>>(self.height())
                    .trust()
        }
    }

    pub fn get_pair_mut(&mut self) -> &mut PairDyn<T, P, D>
        where P: GetMut
    {
        let height = self.height();
        unsafe {
            self.raw.get_mut::<PairDyn<T, P, D>>(height)
                    .trust()
        }
    }
}

impl<T, P: Ptr, D: Digest> TipDyn<T, P, D> {
    /// Returns the height of this tip.
    pub fn height(&self) -> NonZeroHeight {
        self.height.to_nonzero_height()
    }

    /// Gets a commitment to the pair owned by this tip, re-hashing if necessary.
    pub fn pair_commit(&self) -> HashCommit<Pair<T::Commitment, (), D>, D>
        where T: Commit
    {
        self.try_pair_commit()
            .unwrap_or_else(|| self.calc_pair_commit())
    }

    fn calc_pair_commit(&self) -> HashCommit<Pair<T::Commitment, (), D>, D>
        where T: Commit
    {
        let pair = self.try_get_dirty_pair()
                       .ok().expect("digest missing yet tip ptr clean");
        let hash_commit = HashCommit::new(pair);
        self.raw.set_digest(hash_commit.digest());
        hash_commit
    }

    /// Gets a commitment to the pair owned by this tip, if already available.
    pub fn try_pair_commit(&self) -> Option<HashCommit<Pair<T::Commitment, (), D>, D>>
        where T: Commit
    {
        self.raw.digest().map(HashCommit::from_digest)
    }
}

impl<T, P: Ptr, D: Digest> Pair<T, P, D> {
    pub fn try_join(left: PerfectTree<T, P, D>, right: PerfectTree<T, P, D>) -> Result<Self, (PerfectTree<T, P, D>, PerfectTree<T, P, D>)> {
        if left.height() != right.height() {
            panic!("height mismatch")
        } else if let Some(height) = left.height().try_increment() {
            let pair = raw::Pair {
                left: left.into_raw_node(),
                right: right.into_raw_node(),
            };

            Ok(unsafe { Self::from_raw_pair(pair, height) })
        } else {
            Err((left, right))
        }
    }
}

impl<T, P: Ptr, D: Digest> Pair<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    pub fn into_get_leaf(self, idx: usize) -> Option<Leaf<T, P, D>>
        where P: Get
    {
        let len = usize::from(self.len());
        let (left, right) = self.into_split();
        if idx < len / 2 {
            left.into_get_leaf(idx)
        } else if idx < len {
            right.into_get_leaf(idx - (len / 2))
        } else {
            None
        }
    }
}

impl<T, P: Ptr, D: Digest> PairDyn<T, P, D>
where T: Load,
      P::Zone: AsZone<T::Zone>,
{
    pub fn get_leaf(&self, idx: usize) -> Option<Ref<Leaf<T, P, D>>>
        where P: Get
    {
        let len = usize::from(self.len());
        if idx < len / 2 {
            self.left().get_leaf(idx)
        } else if idx < len {
            self.right().get_leaf(idx - (len / 2))
        } else {
            None
        }
    }
}

impl<T, P: Ptr, D: Digest> Pair<T, P, D> {
    pub fn into_split(self) -> (PerfectTree<T, P, D>, PerfectTree<T, P, D>) {
        let height = self.height().decrement();
        let raw = self.into_raw_pair();
        unsafe {
            (PerfectTree::from_raw_node(raw.left, height),
             PerfectTree::from_raw_node(raw.right, height))
        }
    }
}

impl<T, P: Ptr, D: Digest> PairDyn<T, P, D> {
    pub fn height(&self) -> NonZeroHeight {
        self.height.to_nonzero_height()
    }

    pub fn len(&self) -> NonZeroLength {
        NonZeroLength::from_height(self.height())
    }

    pub fn left(&self) -> &PerfectTreeDyn<T, P, D> {
        unsafe {
            PerfectTreeDyn::from_raw_node_ref(&self.raw.left, self.height().decrement())
        }
    }

    pub fn left_mut(&mut self) -> &mut PerfectTreeDyn<T, P, D> {
        let height = self.height().decrement();
        unsafe {
            PerfectTreeDyn::from_raw_node_mut(&mut self.raw.left, height)
        }
    }

    pub fn right(&self) -> &PerfectTreeDyn<T, P, D> {
        unsafe {
            PerfectTreeDyn::from_raw_node_ref(&self.raw.right, self.height().decrement())
        }
    }

    pub fn right_mut(&mut self) -> &mut PerfectTreeDyn<T, P, D> {
        let height = self.height().decrement();
        unsafe {
            PerfectTreeDyn::from_raw_node_mut(&mut self.raw.right, height)
        }
    }
}

// --------- conversions from raw -------------

impl<T, P: Ptr, D: Digest> Pair<T, P, D> {
    pub unsafe fn from_raw_pair(raw: raw::Pair<T, P, D>, height: NonZeroHeight) -> Self {
        Self {
            marker: PhantomData,
            raw: ManuallyDrop::new(raw),
            height,
        }
    }

    pub fn into_raw_pair(self) -> raw::Pair<T, P, D> {
        let this = ManuallyDrop::new(self);
        unsafe { ptr::read(&*this.raw) }
    }
}

impl<T, P: Ptr, D: Digest> PairDyn<T, P, D> {
    pub unsafe fn from_raw_pair_ref(raw: &raw::Pair<T, P, D>, height: NonZeroHeight) -> &Self {
        &*Self::make_fat_ptr(raw as *const _ as *const _, height)
    }

    pub unsafe fn from_raw_pair_mut(raw: &mut raw::Pair<T, P, D>, height: NonZeroHeight) -> &mut Self {
        &mut *Self::make_fat_ptr_mut(raw as *mut _ as *mut _, height)
    }
}

impl<T, P: Ptr, D: Digest> Tip<T, P, D> {
    pub unsafe fn from_raw_node(raw: raw::Node<T, P, D>, height: NonZeroHeight) -> Self {
        Self {
            marker: PhantomData,
            raw: ManuallyDrop::new(raw),
            height,
        }
    }

    pub fn into_raw_node(self) -> raw::Node<T, P, D> {
        let this = ManuallyDrop::new(self);
        unsafe { ptr::read(&*this.raw) }
    }
}

impl<T, P: Ptr, D: Digest> TipDyn<T, P, D> {
    pub unsafe fn from_raw_node_ref(raw: &raw::Node<T, P, D>, height: NonZeroHeight) -> &Self {
        &*Self::make_fat_ptr(raw as *const _ as *const _, height)
    }

    pub unsafe fn from_raw_node_mut(raw: &mut raw::Node<T, P, D>, height: NonZeroHeight) -> &mut Self {
        &mut *Self::make_fat_ptr_mut(raw as *mut _ as *mut _, height)
    }

    pub fn try_get_dirty_pair(&self) -> Result<&PairDyn<T, P, D>, P::Clean> {
        unsafe {
            self.raw.try_get_dirty(self.height())
                    .map(MaybeValid::trust)
        }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTree<T, P, D> {
    pub unsafe fn from_raw_node(raw: raw::Node<T, P, D>, height: Height) -> Self {
        Self {
            marker: PhantomData,
            raw: ManuallyDrop::new(raw),
            height,
        }
    }

    pub fn into_raw_node(self) -> raw::Node<T, P, D> {
        let this = ManuallyDrop::new(self);
        unsafe { ptr::read(&*this.raw) }
    }
}

impl<T, P: Ptr, D: Digest> PerfectTreeDyn<T, P, D> {
    pub unsafe fn from_raw_node_ref(raw: &raw::Node<T, P, D>, height: Height) -> &Self {
        &*Self::make_fat_ptr(raw as *const _ as *const _, height)
    }

    pub unsafe fn from_raw_node_mut(raw: &mut raw::Node<T, P, D>, height: Height) -> &mut Self {
        &mut *Self::make_fat_ptr_mut(raw as *mut _ as *mut _, height)
    }
}

// ------- pointee impls ----------

macro_rules! impl_pointee {
    ($t:ident, $meta_ty:ty) => {
        impl<T, P: Ptr, D: Digest> Pointee for $t<T, P, D> {
            type Metadata = $meta_ty;
            type LayoutError = Infallible;

            fn metadata(ptr: *const Self) -> Self::Metadata {
                unsafe {
                    let ptr: *const [()] = mem::transmute(ptr);
                    let len: usize = ptr.len();

                    <$meta_ty>::try_from(len)
                               .unwrap_or_else(|_|
                                   unreachable_unchecked!("invalid metadata")
                               )
                }
            }

            fn make_fat_ptr(thin: *const (), height: Self::Metadata) -> *const Self {
                let height = height.get();
                let height: u8 = height.into();
                let ptr = ptr::slice_from_raw_parts(thin, height.into());
                unsafe { mem::transmute(ptr) }
            }

            fn make_fat_ptr_mut(thin: *mut (), height: Self::Metadata) -> *mut Self {
                let height = height.get();
                let height: u8 = height.into();
                let ptr = ptr::slice_from_raw_parts_mut(thin, height.into());
                unsafe { mem::transmute(ptr) }
            }
        }
    }
}

impl_pointee!(PerfectTreeDyn, Height);
impl_pointee!(TipDyn, NonZeroHeight);
impl_pointee!(PairDyn, NonZeroHeight);

// --------- deref impls ----------

macro_rules! impl_deref {
    ($t:ident => $u:ident) => {
        impl<T, P: Ptr, D: Digest> Borrow<$u<T, P, D>> for $t<T, P, D> {
            fn borrow(&self) -> &$u<T, P, D> {
                unsafe {
                    &*$u::make_fat_ptr(self as *const _ as *const (), self.height)
                }
            }
        }

        impl<T, P: Ptr, D: Digest> BorrowMut<$u<T, P, D>> for $t<T, P, D> {
            fn borrow_mut(&mut self) -> &mut $u<T, P, D> {
                unsafe {
                    &mut *$u::make_fat_ptr_mut(self as *mut _ as *mut (), self.height)
                }
            }
        }

        unsafe impl<T, P: Ptr, D: Digest> Take<$u<T, P, D>> for $t<T, P, D> {
            fn take_unsized<F, R>(self, f: F) -> R
                where F: FnOnce(RefOwn<$u<T, P, D>>) -> R
            {
                let mut this = ManuallyDrop::new(self);
                let this_dyn: &mut $u<T, P, D> = this.deref_mut().borrow_mut();

                unsafe {
                    f(RefOwn::new_unchecked(this_dyn))
                }
            }
        }

        impl<T, P: Ptr, D: Digest> IntoOwned for $u<T, P, D> {
            type Owned = $t<T, P, D>;

            fn into_owned(this: RefOwn<'_, Self>) -> Self::Owned {
                let this = RefOwn::leak(this);
                unsafe {
                    $t {
                        marker: PhantomData,
                        height: this.height(),
                        raw: ptr::read(&this.raw),
                    }
                }
            }
        }

        impl<T, P: Ptr, D: Digest> Deref for $t<T, P, D> {
            type Target = $u<T, P, D>;

            fn deref(&self) -> &Self::Target {
                self.borrow()
            }
        }

        impl<T, P: Ptr, D: Digest> DerefMut for $t<T, P, D> {
            fn deref_mut(&mut self) -> &mut Self::Target {
                self.borrow_mut()
            }
        }
    }
}

impl_deref!(PerfectTree => PerfectTreeDyn);
impl_deref!(Tip => TipDyn);
impl_deref!(Pair => PairDyn);

// ------- hoard impls ----------

#[derive(Debug, Error)]
#[doc(hidden)]
pub enum DecodePerfectTreeBytesError<Raw: error::Error, Height: error::Error> {
    #[error("failed to decode perfect tree raw node: {0}")]
    Raw(Raw),
    #[error("failed to decode perfect tree height: {0}")]
    Height(Height),
}

impl<T, P: Ptr, D: Digest> Blob for PerfectTree<T, P, D>
where T: 'static,
      P: Blob,
{
    const SIZE: usize = <raw::Node<T, P, D> as Blob>::SIZE + <Height as Blob>::SIZE;
    type DecodeBytesError = DecodePerfectTreeBytesError<<raw::Node<T, P, D> as Blob>::DecodeBytesError, <Height as Blob>::DecodeBytesError>;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .write_field(&self.height)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(Self::DecodeBytesError::Raw)?;
        let height = fields.trust_field().map_err(Self::DecodeBytesError::Height)?;
        fields.assert_done();
        Ok(unsafe { Self::from_raw_node(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> Load for PerfectTree<T, P, D>
where T: Load
{
    type Blob = PerfectTree<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_maybe_valid(blob: MaybeValid<&Self::Blob>, zone: &Self::Zone) -> MaybeValid<Self> {
        let blob = blob.trust();
        let height = blob.height;
        let raw_ref = &*blob.raw;
        let raw = Load::load(raw_ref, zone);
        unsafe { Self::from_raw_node(raw, height) }.into()
    }
}


#[derive(Debug, Error)]
#[error("failed to decode perfect tree dyn node: {0}")]
#[doc(hidden)]
pub struct DecodePerfectTreeDynBytesError<Raw: error::Error>(Raw);

unsafe impl<T, P: Ptr, D: Digest> BlobDyn for PerfectTreeDyn<T, P, D>
where T: 'static,
      P: Blob,
{
    type DecodeBytesError = DecodePerfectTreeDynBytesError<<raw::Node<T, P, D> as Blob>::DecodeBytesError>;

    fn try_size(_height: Self::Metadata) -> Result<usize, Infallible> {
        Ok(<raw::Node<T, P, D> as Blob>::SIZE)
    }

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self::Owned>, Self::DecodeBytesError> {
        let height = src.metadata();
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(DecodePerfectTreeDynBytesError)?;
        fields.assert_done();
        Ok(unsafe { PerfectTree::from_raw_node(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> LoadRef for PerfectTreeDyn<T, P, D>
where T: Load
{
    type BlobDyn = PerfectTreeDyn<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_owned_from_bytes(src: Bytes<'_, Self::BlobDyn>, zone: &Self::Zone)
        -> Result<MaybeValid<Self::Owned>, <Self::BlobDyn as BlobDyn>::DecodeBytesError>
    {
        let blob = <Self::BlobDyn as BlobDyn>::decode_bytes(src)?.trust();
        let owned = PerfectTree::<T, P, D>::load(&blob, zone);
        Ok(MaybeValid::from(owned))
    }
}

#[derive(Debug, Error)]
#[doc(hidden)]
pub enum DecodeTipBytesError<Raw: error::Error, Height: error::Error> {
    #[error("failed to decode tip raw node: {0}")]
    Raw(Raw),
    #[error("failed to decode tip height: {0}")]
    Height(Height),
}

impl<T, P: Ptr, D: Digest> Blob for Tip<T, P, D>
where T: 'static,
      P: Blob,
{
    const SIZE: usize = <raw::Node<T, P, D> as Blob>::SIZE + <NonZeroHeight as Blob>::SIZE;
    type DecodeBytesError = DecodeTipBytesError<<raw::Node<T, P, D> as Blob>::DecodeBytesError, <NonZeroHeight as Blob>::DecodeBytesError>;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .write_field(&self.height)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(Self::DecodeBytesError::Raw)?;
        let height = fields.trust_field().map_err(Self::DecodeBytesError::Height)?;
        fields.assert_done();
        Ok(unsafe { Self::from_raw_node(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> Load for Tip<T, P, D>
where T: Load
{
    type Blob = Tip<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_maybe_valid(blob: MaybeValid<&Self::Blob>, zone: &Self::Zone) -> MaybeValid<Self> {
        let blob = blob.trust();
        let height = blob.height;
        let raw_ref = &*blob.raw;
        let raw = Load::load(raw_ref, zone);
        unsafe { Self::from_raw_node(raw, height) }.into()
    }
}

#[derive(Debug, Error)]
#[error("failed to decode tip dyn node: {0}")]
#[doc(hidden)]
pub struct DecodeTipDynBytesError<Raw: error::Error>(Raw);

unsafe impl<T, P: Ptr, D: Digest> BlobDyn for TipDyn<T, P, D>
where T: 'static,
      P: Blob,
{
    type DecodeBytesError = DecodeTipDynBytesError<<raw::Node<T, P, D> as Blob>::DecodeBytesError>;

    fn try_size(_height: Self::Metadata) -> Result<usize, Infallible> {
        Ok(<raw::Node<T, P, D> as Blob>::SIZE)
    }

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self::Owned>, Self::DecodeBytesError> {
        let height = src.metadata();
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(DecodeTipDynBytesError)?;
        fields.assert_done();
        Ok(unsafe { Tip::from_raw_node(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> LoadRef for TipDyn<T, P, D>
where T: Load
{
    type BlobDyn = TipDyn<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_owned_from_bytes(src: Bytes<'_, Self::BlobDyn>, zone: &Self::Zone)
        -> Result<MaybeValid<Self::Owned>, <Self::BlobDyn as BlobDyn>::DecodeBytesError>
    {
        let blob = <Self::BlobDyn as BlobDyn>::decode_bytes(src)?.trust();
        let owned = Tip::<T, P, D>::load(&blob, zone);
        Ok(MaybeValid::from(owned))
    }
}

#[derive(Debug, Error)]
#[doc(hidden)]
pub enum DecodePairBytesError<Raw: error::Error, Height: error::Error> {
    #[error("failed to decode pair raw data: {0}")]
    Raw(Raw),
    #[error("failed to decode pair height: {0}")]
    Height(Height),
}

impl<T, P: Ptr, D: Digest> Blob for Pair<T, P, D>
where T: 'static,
      P: Blob,
{
    const SIZE: usize = <raw::Pair<T, P, D> as Blob>::SIZE + <NonZeroHeight as Blob>::SIZE;
    type DecodeBytesError = DecodePairBytesError<<raw::Pair<T, P, D> as Blob>::DecodeBytesError, <NonZeroHeight as Blob>::DecodeBytesError>;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .write_field(&self.height)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(Self::DecodeBytesError::Raw)?;
        let height = fields.trust_field().map_err(Self::DecodeBytesError::Height)?;
        fields.assert_done();
        Ok(unsafe { Self::from_raw_pair(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> Load for Pair<T, P, D>
where T: Load
{
    type Blob = Pair<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_maybe_valid(blob: MaybeValid<&Self::Blob>, zone: &Self::Zone) -> MaybeValid<Self> {
        let blob = blob.trust();
        let height = blob.height;
        let raw_ref = &*blob.raw;
        let raw = Load::load(raw_ref, zone);
        unsafe { Self::from_raw_pair(raw, height) }.into()
    }
}

#[derive(Debug, Error)]
#[error("failed to decode pair dyn data: {0}")]
#[doc(hidden)]
pub struct DecodePairDynBytesError<Raw: error::Error>(Raw);

unsafe impl<T, P: Ptr, D: Digest> BlobDyn for PairDyn<T, P, D>
where T: 'static,
      P: Blob,
{
    type DecodeBytesError = DecodePairDynBytesError<<raw::Pair<T, P, D> as Blob>::DecodeBytesError>;

    fn try_size(_height: Self::Metadata) -> Result<usize, Infallible> {
        Ok(<raw::Pair<T, P, D> as Blob>::SIZE)
    }

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&*self.raw)
           .done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self::Owned>, Self::DecodeBytesError> {
        let height = src.metadata();
        let mut fields = src.struct_fields();
        let raw = fields.trust_field().map_err(DecodePairDynBytesError)?;
        fields.assert_done();
        Ok(unsafe { Pair::from_raw_pair(raw, height) }.into())
    }
}

impl<T, P: Ptr, D: Digest> LoadRef for PairDyn<T, P, D>
where T: Load
{
    type BlobDyn = PairDyn<T::Blob, P::Blob, D>;
    type PtrClean = P::Clean;
    type Zone = P::Zone;

    fn load_owned_from_bytes(src: Bytes<'_, Self::BlobDyn>, zone: &Self::Zone)
        -> Result<MaybeValid<Self::Owned>, <Self::BlobDyn as BlobDyn>::DecodeBytesError>
    {
        let blob = <Self::BlobDyn as BlobDyn>::decode_bytes(src)?.trust();
        let owned = Pair::<T, P, D>::load(&blob, zone);
        Ok(MaybeValid::from(owned))
    }
}

// -------- drop impls ------------
impl<T, P: Ptr, D: Digest> Drop for PerfectTreeDyn<T, P, D> {
    fn drop(&mut self) {
        match self.kind_mut() {
            Kind::Leaf(leaf) => unsafe { ptr::drop_in_place(leaf) },
            Kind::Tip(tip) => unsafe { ptr::drop_in_place(tip) },
        }
    }
}

impl<T, P: Ptr, D: Digest> Drop for PerfectTree<T, P, D> {
    fn drop(&mut self) {
        unsafe { ptr::drop_in_place(self.deref_mut()) }
    }
}

impl<T, P: Ptr, D: Digest> Drop for TipDyn<T, P, D> {
    fn drop(&mut self) {
        let height = self.height();
        unsafe {
            self.raw.ptr.dealloc::<PairDyn<T, P, D>>(height);
        }
    }
}

impl<T, P: Ptr, D: Digest> Drop for Tip<T, P, D> {
    fn drop(&mut self) {
        unsafe { ptr::drop_in_place(self.deref_mut()) }
    }
}

impl<T, P: Ptr, D: Digest> Drop for PairDyn<T, P, D> {
    fn drop(&mut self) {
        unsafe {
            ptr::drop_in_place(self.left_mut());
            ptr::drop_in_place(self.right_mut());
        }
    }
}

impl<T, P: Ptr, D: Digest> Drop for Pair<T, P, D> {
    fn drop(&mut self) {
        unsafe { ptr::drop_in_place(self.deref_mut()) }
    }
}


// -------------- fmt::Debug impls ---------------

impl<T, P: Ptr, D: Digest> fmt::Debug for PerfectTree<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind().fmt(f)
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for PerfectTreeDyn<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind().fmt(f)
    }
}

impl<T, P: Ptr, D: Digest> TipDyn<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt_debug_impl(&self, name: &'static str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(name)
            .field("digest", &self.raw.digest())
            .field("ptr", &self.try_get_dirty_pair()
                               .map_err(P::from_clean))
            .field("height", &self.height())
            .finish()
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for Tip<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_debug_impl("Tip", f)
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for TipDyn<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_debug_impl("TipDyn", f)
    }
}

impl<T, P: Ptr, D: Digest> PairDyn<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt_debug_impl(&self, name: &'static str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct(name)
            .field("left", &self.left())
            .field("right", &self.right())
            .field("height", &self.height())
            .finish()
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for Pair<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_debug_impl("Pair", f)
    }
}

impl<T, P: Ptr, D: Digest> fmt::Debug for PairDyn<T, P, D>
where T: fmt::Debug, P: fmt::Debug, D: fmt::Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_debug_impl("PairDyn", f)
    }
}

// --------- commit impls -----------

impl<T, P: Ptr, D: Digest> Commit for PairDyn<T, P, D>
where T: Commit,
{
    type Commitment = Pair<T::Commitment, (), D>;

    fn to_commitment(&self) -> Self::Commitment {
        let left = self.left().to_commitment();
        let right = self.right().to_commitment();

        Pair::try_join(left, right).ok().unwrap()
    }
}

impl<T, P: Ptr, D: Digest> Commit for TipDyn<T, P, D>
where T: Commit,
{
    type Commitment = Tip<T::Commitment, (), D>;

    fn to_commitment(&self) -> Self::Commitment {
        let digest = self.pair_commit().digest();
        let raw = raw::Node::new(Some(digest), ());
        unsafe { Tip::from_raw_node(raw, self.height()) }
    }
}

impl<T, P: Ptr, D: Digest> Commit for PerfectTreeDyn<T, P, D>
where T: Commit,
{
    type Commitment = PerfectTree<T::Commitment, (), D>;

    fn to_commitment(&self) -> Self::Commitment {
        match self.kind() {
            Kind::Leaf(leaf) => leaf.to_commitment().into(),
            Kind::Tip(tip) => tip.to_commitment().into(),
        }
    }
}

macro_rules! impl_commit_for_sized {
    ($( $t:ident, )+) => {$(
        impl<T, P: Ptr, D: Digest> Commit for $t<T, P, D>
        where T: Commit
        {
            type Commitment = $t<T::Commitment, (), D>;

            fn to_commitment(&self) -> Self::Commitment {
                self.deref().to_commitment()
            }
        }
    )+}
}

impl_commit_for_sized! {
    Pair,
    Tip,
    PerfectTree,
}

// --------- save impls ------------

#[doc(hidden)]
pub enum PerfectTreeDynSavePoll<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> {
    Leaf(Box<LeafSavePoll<Q, T, P, D>>),
    Tip(Box<TipDynSavePoll<Q, T, P, D>>),
}

#[doc(hidden)]
pub struct PerfectTreeSavePoll<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest>(
    PerfectTreeDynSavePoll<Q, T, P, D>
);

#[doc(hidden)]
pub struct TipDynSavePoll<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> {
    height: NonZeroHeight,
    digest: D,
    state: State<Q, T, P, D>,
}

enum State<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> {
    Clean(P::Clean),
    Dirty(PairDynSavePoll<Q, T, P, D>),
    Done(Q),
}


#[doc(hidden)]
pub struct PairDynSavePoll<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> {
    left: PerfectTreeDynSavePoll<Q, T, P, D>,
    right: PerfectTreeDynSavePoll<Q, T, P, D>,
}

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> PerfectTreeDynSavePoll<Q, T, P, D> {
    pub(crate) fn encode_raw_node_blob(&self) -> raw::Node<T::DstBlob, Q, D> {
        match self {
            Self::Leaf(leaf) => leaf.encode_raw_node_blob(),
            Self::Tip(tip) => tip.encode_raw_node_blob(),
        }
    }
}

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> TipDynSavePoll<Q, T, P, D> {
    fn encode_raw_node_blob(&self) -> raw::Node<T::DstBlob, Q, D> {
        match self.state {
            State::Done(ptr) => raw::Node::new(Some(self.digest), ptr),
            State::Clean(_) | State::Dirty(_) => panic!(),
        }
    }
}

impl<Q: PtrBlob, T: Save<Q>, P: Ptr, D: Digest> PairDynSavePoll<Q, T, P, D> {
    fn encode_raw_pair_blob(&self) -> raw::Pair<T::DstBlob, Q, D> {
        raw::Pair {
            left: self.left.encode_raw_node_blob(),
            right: self.right.encode_raw_node_blob(),
        }
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRefPoll for PairDynSavePoll<Q, T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type SrcPtr = P::Clean;
    type DstPtr = Q;
    type DstBlob = PairDyn<T::DstBlob, Q, D>;

    fn blob_metadata(&self) -> NonZeroHeight {
        self.left.blob_metadata()
                 .try_increment().expect("valid metadata")
    }

    fn save_ref_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        self.left.save_ref_poll(saver)?;
        self.right.save_ref_poll(saver)
    }

    fn encode_blob_dyn_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob> {
        dst.write_struct()
           .write_field(&self.encode_raw_pair_blob())
           .done()
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRefPoll for PerfectTreeDynSavePoll<Q, T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type SrcPtr = P::Clean;
    type DstPtr = Q;
    type DstBlob = PerfectTreeDyn<T::DstBlob, Q, D>;

    fn blob_metadata(&self) -> Height {
        match self {
            Self::Leaf(_) => Height::ZERO,
            Self::Tip(tip) => tip.blob_metadata().into(),
        }
    }

    fn save_ref_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        match self {
            Self::Leaf(leaf) => leaf.save_poll(saver),
            Self::Tip(tip) => tip.save_ref_poll(saver),
        }
    }

    fn encode_blob_dyn_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob> {
        dst.write_struct()
           .write_field(&self.encode_raw_node_blob())
           .done()
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRefPoll for TipDynSavePoll<Q, T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type SrcPtr = P::Clean;
    type DstPtr = Q;
    type DstBlob = TipDyn<T::DstBlob, Q, D>;

    fn blob_metadata(&self) -> NonZeroHeight {
        self.height
    }

    fn save_ref_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = P::Clean, DstPtr = Q>
    {
        loop {
            self.state = match &mut self.state {
                State::Clean(p_clean) => {
                    match saver.save_ptr::<PairDyn<T, P, D>>(*p_clean, self.height)? {
                        Ok(q_ptr) => State::Done(q_ptr),
                        Err(target_poll) => State::Dirty(target_poll),
                    }
                },
                State::Dirty(target) => {
                    target.save_ref_poll(saver)?;

                    let q_ptr = saver.save_blob_with(target.blob_metadata(), |dst| {
                        target.encode_blob_dyn_bytes(dst)
                    })?;
                    State::Done(q_ptr)
                },
                State::Done(_) => break Ok(()),
            };
        }
    }

    fn encode_blob_dyn_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob> {
        dst.write_struct()
           .write_field(&self.encode_raw_node_blob())
           .done()
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRef<Q> for PerfectTreeDyn<T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type DstBlob = PerfectTreeDyn<T::DstBlob, Q, D>;
    type SaveRefPoll = PerfectTreeDynSavePoll<Q, T, P, D>;

    fn init_save_ref(&self) -> Self::SaveRefPoll {
        match self.kind() {
            Kind::Leaf(leaf) => PerfectTreeDynSavePoll::Leaf(leaf.init_save().into()),
            Kind::Tip(tip) => PerfectTreeDynSavePoll::Tip(tip.init_save_ref().into()),
        }
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRef<Q> for TipDyn<T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type DstBlob = TipDyn<T::DstBlob, Q, D>;
    type SaveRefPoll = TipDynSavePoll<Q, T, P, D>;

    fn init_save_ref(&self) -> Self::SaveRefPoll {
        TipDynSavePoll {
            height: self.height(),
            digest: self.pair_commit().digest(),
            state: match self.try_get_dirty_pair() {
                Ok(pair) => State::Dirty(pair.init_save_ref()),
                Err(p_clean) => State::Clean(p_clean),
            }
        }
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SaveRef<Q> for PairDyn<T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type DstBlob = PairDyn<T::DstBlob, Q, D>;
    type SaveRefPoll = PairDynSavePoll<Q, T, P, D>;

    fn init_save_ref(&self) -> Self::SaveRefPoll {
        PairDynSavePoll {
            left: self.left().init_save_ref(),
            right: self.right().init_save_ref(),
        }
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> SavePoll for PerfectTreeSavePoll<Q, T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type SrcPtr = P::Clean;
    type DstPtr = Q;
    type DstBlob = PerfectTree<T::DstBlob, Q, D>;

    fn save_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        self.0.save_ref_poll(saver)
    }

    fn encode_blob(&self) -> Self::DstBlob {
        let raw = self.0.encode_raw_node_blob();
        let height = self.0.blob_metadata();

        unsafe {
            PerfectTree::from_raw_node(raw, height)
        }
    }
}

impl<Q: PtrBlob, T, P: Ptr, D: Digest> Save<Q> for PerfectTree<T, P, D>
where T: Commit + Save<Q>,
      P::Zone: AsZone<T::Zone>,
      P::Clean: From<T::PtrClean>,
{
    type DstBlob = PerfectTree<T::DstBlob, Q, D>;
    type SavePoll = PerfectTreeSavePoll<Q, T, P, D>;

    fn init_save(&self) -> Self::SavePoll {
        PerfectTreeSavePoll(
            self.deref().init_save_ref()
        )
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
        let leaf0 = PerfectTree::<u8, Heap>::new_leaf(0u8);
        let leaf1 = PerfectTree::<u8, Heap>::new_leaf(1u8);
        let tree0 = PerfectTree::try_join(leaf0, leaf1).unwrap();

        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&tree0).unwrap();
        assert_eq!(offset, 82);
        assert_eq!(buf, vec![
            0, // u8
            1, // u8

            // leaf 0
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,

            // leaf 1
            1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            1, 0, 0, 0, 0, 0, 0, 0,

            146, 245, 11, 56, 0, 112, 1, 38, 17, 4, 15, 207, 40, 126, 207, 148, 51, 140, 180, 214, 185, 96, 155, 19, 181, 40, 39, 191, 210, 34, 244, 149,
            2, 0, 0, 0, 0, 0, 0, 0,
            1 // height
        ]);
    }

    #[test]
    fn test_get() {
        let leaf0 = PerfectTree::<u8, Heap>::new_leaf(0u8);
        let leaf1 = PerfectTree::<u8, Heap>::new_leaf(1u8);
        let tree0 = PerfectTree::try_join(leaf0, leaf1).unwrap();
        assert_eq!(tree0.get(0).unwrap(), &0);
        assert_eq!(tree0.get(1).unwrap(), &1);
        assert_eq!(tree0.get(2), None);
        assert_eq!(tree0.get(usize::MAX), None);
    }

    #[test]
    fn perfecttree_single_leaf_height_zero() {
        let tree = PerfectTree::<u32, Heap>::new_leaf(42u32);
        assert_eq!(tree.height(), Height::ZERO);
        assert_eq!(usize::from(tree.len()), 1);
    }

    #[test]
    fn perfecttree_join_two_leaves_height_one() {
        let left = PerfectTree::<u32, Heap>::new_leaf(10u32);
        let right = PerfectTree::<u32, Heap>::new_leaf(20u32);
        let tree = PerfectTree::try_join(left, right).unwrap();
        assert_eq!(tree.height(), Height::try_from(1u8).unwrap());
        assert_eq!(usize::from(tree.len()), 2);
    }

    #[test]
    fn perfecttree_four_items_height_two() {
        let a = PerfectTree::<u8, Heap>::new_leaf(1);
        let b = PerfectTree::<u8, Heap>::new_leaf(2);
        let c = PerfectTree::<u8, Heap>::new_leaf(3);
        let d = PerfectTree::<u8, Heap>::new_leaf(4);
        let left = PerfectTree::try_join(a, b).unwrap();
        let right = PerfectTree::try_join(c, d).unwrap();
        let tree = PerfectTree::try_join(left, right).unwrap();
        assert_eq!(tree.height(), Height::try_from(2u8).unwrap());
        assert_eq!(usize::from(tree.len()), 4);
    }

    #[test]
    fn perfecttree_get_all_four_items() {
        let a = PerfectTree::<u8, Heap>::new_leaf(10);
        let b = PerfectTree::<u8, Heap>::new_leaf(20);
        let c = PerfectTree::<u8, Heap>::new_leaf(30);
        let d = PerfectTree::<u8, Heap>::new_leaf(40);
        let left = PerfectTree::try_join(a, b).unwrap();
        let right = PerfectTree::try_join(c, d).unwrap();
        let tree = PerfectTree::try_join(left, right).unwrap();

        assert_eq!(tree.get(0).unwrap(), &10);
        assert_eq!(tree.get(1).unwrap(), &20);
        assert_eq!(tree.get(2).unwrap(), &30);
        assert_eq!(tree.get(3).unwrap(), &40);
        assert_eq!(tree.get(4), None);
    }

    #[test]
    fn perfecttree_into_get_single_leaf() {
        let tree = PerfectTree::<u32, Heap>::new_leaf(77u32);
        let val = tree.into_get(0).unwrap();
        assert_eq!(val, 77u32);
    }

    #[test]
    fn perfecttree_into_get_oob_returns_none() {
        let tree = PerfectTree::<u32, Heap>::new_leaf(1u32);
        assert!(tree.into_get(1).is_none());
    }

    #[test]
    fn perfecttree_join_mismatched_heights_panics() {
        let leaf = PerfectTree::<u8, Heap>::new_leaf(1);
        let a = PerfectTree::<u8, Heap>::new_leaf(2);
        let b = PerfectTree::<u8, Heap>::new_leaf(3);
        let pair = PerfectTree::try_join(a, b).unwrap();

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            PerfectTree::try_join(leaf, pair)
        }));
        assert!(result.is_err());
    }

    #[test]
    fn perfecttree_save_and_load_roundtrip() {
        let a = PerfectTree::<u8, Heap>::new_leaf(100);
        let b = PerfectTree::<u8, Heap>::new_leaf(200);
        let tree = PerfectTree::try_join(a, b).unwrap();

        let saver = OffsetSaver::new(&[][..]);
        let (offset, buf) = saver.try_save(&tree).unwrap();

        let map: &[u8] = &buf;
        let key = Key::<[u8]>::from_blob(offset, &map);
        let bag: Bag<PerfectTree<u8, Key<[u8]>>, _> = unsafe { Bag::from_raw_parts(key, ()) };
        let loaded = bag.get();
        assert_eq!(loaded.get(0).unwrap(), &100);
        assert_eq!(loaded.get(1).unwrap(), &200);
    }

    #[test]
    fn perfecttree_into_kind_leaf() {
        let tree = PerfectTree::<u8, Heap>::new_leaf(5);
        match tree.into_kind() {
            Kind::Leaf(leaf) => assert_eq!(*leaf.get(), 5),
            Kind::Tip(_) => panic!("expected leaf, got tip"),
        }
    }

    #[test]
    fn perfecttree_into_kind_tip() {
        let a = PerfectTree::<u8, Heap>::new_leaf(1);
        let b = PerfectTree::<u8, Heap>::new_leaf(2);
        let tree = PerfectTree::try_join(a, b).unwrap();
        match tree.into_kind() {
            Kind::Leaf(_) => panic!("expected tip, got leaf"),
            Kind::Tip(tip) => {
                let pair = tip.into_get_pair();
                let (left, right) = pair.into_split();
                assert_eq!(left.into_get(0).unwrap(), 1);
                assert_eq!(right.into_get(0).unwrap(), 2);
            }
        }
    }

    #[test]
    fn perfecttree_commitment_left_right_differ() {
        // Build a tree with different left and right children.
        // The commitment should reflect both sides, not hash left twice.
        let left = PerfectTree::<u8, Heap>::new_leaf(1u8);
        let right = PerfectTree::<u8, Heap>::new_leaf(2u8);
        let tree = PerfectTree::try_join(left, right).unwrap();

        // Build a tree with identical children for comparison.
        let same_left = PerfectTree::<u8, Heap>::new_leaf(1u8);
        let same_right = PerfectTree::<u8, Heap>::new_leaf(1u8);
        let tree_same = PerfectTree::try_join(same_left, same_right).unwrap();

        let commit_different = tree.to_commitment();
        let commit_same = tree_same.to_commitment();

        // If the bug existed (left hashed twice), tree(1,2) would match tree(1,1).
        // After the fix, they must differ.
        let hash_different = HashCommit::<PerfectTree<u8, (), Sha256Digest>>::new(&commit_different);
        let hash_same = HashCommit::<PerfectTree<u8, (), Sha256Digest>>::new(&commit_same);
        assert_ne!(hash_different.digest(), hash_same.digest(),
            "commitments of trees with different children must differ");
    }
}
