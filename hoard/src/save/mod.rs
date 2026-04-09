//! Saving data in zones.

use crate::load::*;
use crate::blob::*;
use crate::pointee::Pointee;
use crate::ptr::{Ptr, PtrClean, PtrBlob, AsZone};

pub mod impls;

/// The driver that coordinates saving data into a target zone.
///
/// A `Saver` resolves clean pointers (by looking them up in the source zone),
/// polls save operations to completion, and writes blob data to the destination.
pub trait Saver {
    /// The error type for save operations.
    type Error;

    /// The source clean pointer type (from the source zone).
    type SrcPtr : PtrClean;

    /// The destination pointer blob type (for the target zone).
    type DstPtr : PtrBlob;

    /// Resolves a clean pointer, returning either the destination pointer or a save poll to drive.
    fn save_ptr<T: ?Sized>(&mut self, ptr: Self::SrcPtr, metadata: T::Metadata)
        -> Result<Result<Self::DstPtr, T::SaveRefPoll>, Self::Error>
        where T: SaveRef<Self::DstPtr>,
              <Self::SrcPtr as Ptr>::Zone: AsZone<T::Zone>;

    /// Drives a save poll forward, resolving any nested pointers.
    fn poll<T>(&mut self, poll: &mut T) -> Result<(), Self::Error>
        where T: SaveRefPoll<DstPtr = Self::DstPtr>,
              Self::SrcPtr: From<T::SrcPtr>,
              <Self::SrcPtr as Ptr>::Zone: AsZone<<T::SrcPtr as Ptr>::Zone>;

    /// Drives a save poll to completion and writes the blob, returning the destination pointer.
    fn poll_ref<T>(&mut self, poll: &mut T) -> Result<Self::DstPtr, Self::Error>
        where T: SaveRefPoll<DstPtr = Self::DstPtr>,
              Self::SrcPtr: From<T::SrcPtr>,
              <Self::SrcPtr as Ptr>::Zone: AsZone<<T::SrcPtr as Ptr>::Zone>;

    /// Allocates space for a blob and writes it using the provided callback.
    fn save_blob_with<T: ?Sized, F>(&mut self, metadata: T::Metadata, f: F) -> Result<Self::DstPtr, Self::Error>
        where T: BlobDyn,
              F: for<'a> FnOnce(BytesUninit<'a, T>) -> Bytes<'a, T>;

}

/// A sized type that can be saved (serialized) to a destination zone.
///
/// `Save` is the serialization counterpart to `Load`. Calling `init_save()` returns
/// a `SavePoll` that can be driven to completion by a `Saver`.
pub trait Save<DstPtr> : Load {
    /// The blob type produced by this save.
    type DstBlob : Blob;

    /// The in progress save operation type.
    type SavePoll : SavePoll<SrcPtr = Self::PtrClean, DstPtr = DstPtr, DstBlob = Self::DstBlob>;

    /// Begins saving this value, returning a `SavePoll` to be driven to completion.
    fn init_save(&self) -> Self::SavePoll;

    /// Begins saving from raw bytes, deserializing first.
    fn init_save_from_bytes(bytes: Bytes<'_, Self::Blob>, zone: &Self::Zone)
        -> Result<Self::SavePoll, <Self::Blob as Blob>::DecodeBytesError>
    {
        let this = Self::load_bytes(bytes, zone)?.trust();
        Ok(this.init_save())
    }
}

/// In progress save operation that can be polled to completion.
pub trait SavePoll {
    /// The source clean pointer type.
    type SrcPtr : PtrClean;
    /// The destination pointer type.
    type DstPtr;
    /// The destination blob type.
    type DstBlob : Blob;

    /// Drives the save operation forward, resolving nested pointers via the saver.
    fn save_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>;

    /// Encodes the saved data as a blob. Must only be called after `save_poll` completes.
    fn encode_blob(&self) -> Self::DstBlob;

    /// Encodes the saved data directly into bytes. Must only be called after `save_poll` completes.
    fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob> {
        let blob = self.encode_blob();
        Blob::encode_bytes(&blob, dst)
    }
}

/// Saving of potentially unsized data behind pointers.
///
/// There is a blanket implementation for all `T: Save`.
pub trait SaveRef<DstPtr> : LoadRef {
    type DstBlob : ?Sized + BlobDyn<Metadata = Self::Metadata>;

    type SaveRefPoll : SaveRefPoll<SrcPtr = Self::PtrClean, DstPtr = DstPtr, DstBlob = Self::DstBlob>;

    fn init_save_ref(&self) -> Self::SaveRefPoll;

    fn init_save_ref_from_bytes(bytes: Bytes<'_, Self::BlobDyn>, zone: &Self::Zone)
        -> Result<Self::SaveRefPoll, <Self::BlobDyn as BlobDyn>::DecodeBytesError>
    {
        let this = Self::load_ref_from_bytes(bytes, zone)?.trust();
        Ok(this.init_save_ref())
    }
}

/// In progress save operation for potentially unsized data.
pub trait SaveRefPoll {
    /// The source clean pointer type.
    type SrcPtr : PtrClean;
    /// The destination pointer type.
    type DstPtr;
    /// The destination blob type (possibly unsized).
    type DstBlob : ?Sized + BlobDyn;

    /// Drives the save operation forward for unsized data.
    fn save_ref_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>;

    /// Returns the metadata for the destination blob.
    fn blob_metadata(&self) -> <Self::DstBlob as Pointee>::Metadata;
    /// Encodes the destination blob into bytes.
    fn encode_blob_dyn_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob>;
}

impl<Q, T: Save<Q>> SaveRef<Q> for T {
    type DstBlob = T::DstBlob;
    type SaveRefPoll = T::SavePoll;

    fn init_save_ref(&self) -> Self::SaveRefPoll {
        self.init_save()
    }

    fn init_save_ref_from_bytes(bytes: Bytes<'_, Self::BlobDyn>, zone: &Self::Zone)
        -> Result<Self::SaveRefPoll, <Self::BlobDyn as BlobDyn>::DecodeBytesError>
    {
        Self::init_save_from_bytes(bytes, zone)
    }
}

impl<T: SavePoll> SaveRefPoll for T {
    type SrcPtr = T::SrcPtr;
    type DstPtr = T::DstPtr;
    type DstBlob = T::DstBlob;

    fn save_ref_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        self.save_poll(saver)
    }

    fn blob_metadata(&self) -> () {
    }

    fn encode_blob_dyn_bytes<'a>(&self, dst: BytesUninit<'a, Self::DstBlob>) -> Bytes<'a, Self::DstBlob> {
        self.encode_blob_bytes(dst)
    }
}
