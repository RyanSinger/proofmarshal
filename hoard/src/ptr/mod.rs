//! Copy-on-write pointer functionality, for data that may be stored on disk.

use std::convert::Infallible;
use std::fmt;

use crate::blob::Blob;
use crate::pointee::Pointee;
use crate::validate::MaybeValid;
use crate::owned::{Take, IntoOwned, Ref, RefOwn};
use crate::bag::Bag;
use crate::load::LoadRef;

pub mod heap;
pub use self::heap::Heap;

pub mod key;
pub use self::key::Key;

pub mod error;
pub use self::error::{Error, ErrorKind};


/// Conversion trait for obtaining a reference to a zone of a particular type.
///
/// This enables pointer types to work with zones that implement multiple zone interfaces,
/// by providing a uniform way to extract the relevant zone reference.
pub trait AsZone<Z: ?Sized> {
    /// Returns a reference to the zone.
    fn as_zone(&self) -> &Z;
}

impl<T: ?Sized> AsZone<()> for &'_ T {
    fn as_zone(&self) -> &() {
        &()
    }
}

impl<T: ?Sized> AsZone<T> for T {
    fn as_zone(&self) -> &Self {
        self
    }
}

/// A storage backend identifier.
///
/// Zones represent where data is stored. The unit type `()` is the zone for data that
/// has no external storage (heap allocated or inline). Other zones represent disk backed,
/// network backed, or other storage locations.
pub trait Zone : Copy + AsZone<()> {
    /// A unique identifier for this zone instance, used in error reporting.
    type Id : 'static + Send;
}

impl Zone for () {
    type Id = ();
}

/// A pointer that may hold either "dirty" (in memory) or "clean" (serialized/external) data.
///
/// This is the core pointer trait in hoard. A `Ptr` can contain data directly (dirty) or
/// reference data stored externally (clean). When data is modified, it transitions from clean
/// to dirty (copy on write). The `try_get_dirty` family of methods attempt to access the dirty
/// value, returning `Err(Clean)` if the pointer is in its clean state.
pub trait Ptr : Sized {
    /// The zone this pointer operates in.
    type Zone : Zone;
    /// The clean (serialized, no deallocation needed) form of this pointer.
    type Clean : PtrClean<Zone = Self::Zone, Blob = Self::Blob>;
    /// The raw serialized form of this pointer.
    type Blob : PtrBlob;

    /// Wraps a clean pointer as a `Ptr`.
    fn from_clean(clean: Self::Clean) -> Self;

    /// Deallocates the data behind this pointer.
    ///
    /// # Safety
    ///
    /// Must only be called once. The metadata must match the type that was originally allocated.
    unsafe fn dealloc<T: ?Sized + Pointee>(&mut self, metadata: T::Metadata);
    /// Attempts to get a reference to in memory data, returning the clean pointer if the data is not loaded.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_get_dirty<T: ?Sized + Pointee>(&self, metadata: T::Metadata) -> Result<MaybeValid<&T>, Self::Clean>;
    /// Attempts to get a mutable reference to in memory data, returning the clean pointer if the data is not loaded.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_get_dirty_mut<T: ?Sized + Pointee>(&mut self, metadata: T::Metadata) -> Result<MaybeValid<&mut T>, Self::Clean>;
    /// Attempts to take ownership of dirty data via a callback, returning the clean pointer if the data is not loaded.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_take_dirty_then<T: ?Sized + Pointee, F, R>(self, metadata: T::Metadata, f: F) -> Result<R, Self::Clean>
        where F: FnOnce(MaybeValid<RefOwn<T>>) -> R;

    /// Attempts to take ownership of dirty data, returning the clean pointer if the data is not loaded.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_take_dirty<T: ?Sized>(self, metadata: T::Metadata) -> Result<MaybeValid<T::Owned>, Self::Clean>
        where T: Pointee + IntoOwned
    {
        self.try_take_dirty_then::<T, _, _>(metadata, |src| {
            T::into_owned(src.trust()).into()
        })
    }

    /// Allocates a value behind this pointer type, returning a `Bag`.
    fn alloc<T: ?Sized + Pointee>(src: impl Take<T>) -> Bag<T, Self>
        where Self: Default
    {
        let _ = src;
        panic!("Ptr::alloc is not supported for this pointer type")
    }
}

/// Needs no deallocation; data available.
pub trait PtrClean : Copy {
    /// The zone this clean pointer operates in.
    type Zone : Zone;
    /// The raw serialized form.
    type Blob : PtrBlob;

    /// Returns the zone for this pointer.
    fn zone(&self) -> Self::Zone;
    /// Converts this clean pointer to its raw blob form.
    fn to_blob(self) -> Self::Blob;
    /// Reconstructs a clean pointer from its blob form and a zone reference.
    fn from_blob(blob: Self::Blob, zone: &Self::Zone) -> Self;
}

impl<P: PtrClean> Ptr for P {
    type Zone = P::Zone;
    type Clean = Self;
    type Blob = P::Blob;

    fn from_clean(this: Self) -> Self {
        this
    }

    unsafe fn dealloc<T: ?Sized + Pointee>(&mut self, _metadata: T::Metadata) {
    }

    unsafe fn try_get_dirty<T: ?Sized + Pointee>(&self, _metadata: T::Metadata) -> Result<MaybeValid<&T>, Self::Clean> {
        Err(*self)
    }

    unsafe fn try_get_dirty_mut<T: ?Sized + Pointee>(&mut self, _metadata: T::Metadata) -> Result<MaybeValid<&mut T>, Self::Clean> {
        Err(*self)
    }

    unsafe fn try_take_dirty_then<T: ?Sized + Pointee, F, R>(self, _metadata: T::Metadata, _f: F) -> Result<R, Self::Clean>
        where F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        Err(self)
    }
}

/// A pointer in its raw serialized form (a fixed size blob of bytes).
///
/// `PtrBlob` types are the simplest pointer representation: just a `Copy + Blob` value
/// with no zone information. They serve as the base case in the `PtrClean -> PtrBlob` chain.
pub trait PtrBlob : Copy + Blob {
}

impl<P: PtrBlob> PtrClean for P {
    type Zone = ();
    type Blob = Self;

    fn zone(&self) -> () {
    }

    fn to_blob(self) -> Self {
        self
    }

    fn from_blob(this: Self, _zone: &()) -> Self {
        this
    }
}

impl PtrBlob for Infallible {}
impl PtrBlob for () {}

/// A pointer that can attempt to load and dereference data, possibly failing.
///
/// Unlike `Ptr::try_get_dirty` which only accesses in memory data, `TryGet` can
/// load data from the zone (e.g., from disk) and return it. The load may fail with
/// an `Error` (e.g., I/O error, corrupt data).
pub trait TryGet : Ptr {
    /// The error type returned when loading fails.
    type Error;

    /// Attempts to load and return a reference to the data behind this pointer.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_get<T: ?Sized>(&self, metadata: T::Metadata) -> Result<MaybeValid<Ref<'_, T>>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>;

    /// Attempts to take ownership of the data via a callback, loading from the zone if necessary.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R;

    /// Attempts to take ownership of the data, loading from the zone if necessary.
    ///
    /// # Safety
    ///
    /// The metadata must be correct for the type `T` behind this pointer.
    unsafe fn try_take<T: ?Sized>(self, metadata: T::Metadata) -> Result<MaybeValid<T::Owned>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        self.try_take_then(metadata, |src| T::into_owned(src.trust()).into())
    }
}

/// A pointer that can load and dereference data, panicking on failure.
///
/// This is the infallible counterpart to `TryGet`. Implementations should panic
/// with a meaningful message if loading fails.
pub trait Get : TryGet {
    #[track_caller]
    unsafe fn get<T: ?Sized>(&self, metadata: T::Metadata) -> MaybeValid<Ref<'_, T>>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>;

    #[track_caller]
    unsafe fn take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> R
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R;

    #[track_caller]
    unsafe fn take<T: ?Sized>(self, metadata: T::Metadata) -> MaybeValid<T::Owned>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>
    {
        self.take_then(metadata, |src| T::into_owned(src.trust()).into())
    }
}

/// A pointer that can attempt to load a mutable reference, possibly failing.
pub trait TryGetMut : TryGet {
    unsafe fn try_get_mut<T: ?Sized>(&mut self, metadata: T::Metadata) -> Result<MaybeValid<&mut T>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>;
}

/// A pointer that can load a mutable reference, panicking on failure.
pub trait GetMut : Get + TryGetMut {
    #[track_caller]
    unsafe fn get_mut<T: ?Sized>(&mut self, metadata: T::Metadata) -> MaybeValid<&mut T>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>;
}

