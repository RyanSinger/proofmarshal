use std::convert::TryFrom;
use std::error;
use std::fmt;
use std::ptr::NonNull;

use thiserror::Error;

use crate::blob::{BlobDyn, Bytes};

use super::*;

/// A read only storage backend that maps keys to blob data.
///
/// Implementations include `[u8]` (byte slice), which maps `Offset` keys to byte ranges.
/// Custom implementations could map to files, databases, or network resources.
pub trait Map {
    /// An identifier for this map instance, used in error reporting.
    type Id : 'static + Send + Copy + fmt::Debug + PartialEq + Eq;
    /// The error type for map access failures.
    type Error : error::Error + 'static + Send;
    /// The key type used to look up blobs (e.g. `Offset` for byte slices).
    type Key : PtrBlob;

    /// Returns this map's unique identifier.
    fn id(&self) -> Self::Id;

    /// Looks up a blob by key and passes it to the provided callback.
    fn get_blob_with<T: ?Sized, F, R>(&self, key: Self::Key, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where F: FnOnce(Bytes<T>) -> R,
              T: BlobDyn;
}

impl<M: ?Sized + Map> Map for &'_ M {
    type Id = M::Id;
    type Error = M::Error;
    type Key = M::Key;

    #[inline]
    fn id(&self) -> Self::Id {
        (**self).id()
    }

    fn get_blob_with<T: ?Sized, F, R>(&self, key: Self::Key, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where F: FnOnce(Bytes<T>) -> R,
              T: BlobDyn
    {
        (**self).get_blob_with(key, metadata, f)
    }
}

impl<'a, M: ?Sized + Map> Zone for &'a M {
    type Id = M::Id;
}

/// Error returned when a `[u8]` map access is out of bounds.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("slice map access out of bounds")]
pub struct SliceError;

/// The identity of a `[u8]` slice map, derived from its memory address and length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceId(NonNull<[u8]>);
unsafe impl Send for SliceId {}

impl Map for [u8] {
    type Id = SliceId;
    type Error = SliceError;
    type Key = Offset;

    #[inline]
    fn id(&self) -> Self::Id {
        SliceId(self.into())
    }

    fn get_blob_with<T: ?Sized, F, R>(&self, offset: Offset, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where F: FnOnce(Bytes<T>) -> R,
              T: BlobDyn
    {
        let len = T::try_size(metadata).expect("valid metadata");

        let start: usize = usize::try_from(offset.get()).ok().ok_or(SliceError)?;
        let end = start.checked_add(len).ok_or(SliceError)?;
        let buf: &[u8] = self.get(start .. end).ok_or(SliceError)?;

        let bytes = unsafe { Bytes::new_unchecked(buf.as_ptr(), metadata) };

        Ok(f(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_map() {
        let buf = &[0x12u8, 0x34u8, 0x56u8];

        buf.get_blob_with::<u16, _, _>(Offset::new(0), (), |src| {
            assert_eq!(&*src, &[0x12, 0x34]);
        }).unwrap();

        buf.get_blob_with::<u16, _, _>(Offset::new(1), (), |src| {
            assert_eq!(&*src, &[0x34, 0x56]);
        }).unwrap();

        assert_eq!(buf.get_blob_with::<u16, _, _>(Offset::new(2), (), |_| ()).unwrap_err(),
                   SliceError);
    }
}
