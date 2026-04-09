//! Byte sizes for blobs.

use std::convert::{Infallible, TryFrom};
use std::fmt;
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ops::{Deref, DerefMut};
use std::slice;

use crate::pointee::Pointee;

use super::{Blob, BlobDyn, MaybeValid};

/// A byte slice whose length is guaranteed to be the correct size for a blob.
pub struct Bytes<'a, T: ?Sized + BlobDyn> {
    marker: PhantomData<&'a [u8]>,
    ptr: *const T,
}

/// A `Bytes` that has been validated (decoded successfully from a blob).
pub struct ValidBytes<'a, T: ?Sized + BlobDyn>(Bytes<'a, T>);

impl<'a, T: ?Sized + BlobDyn> Clone for Bytes<'a, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'a, T: ?Sized + BlobDyn> Copy for Bytes<'a, T> {}

impl<'a, T: ?Sized + BlobDyn> Clone for ValidBytes<'a, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'a, T: ?Sized + BlobDyn> Copy for ValidBytes<'a, T> {}

/// Uninitialized `Bytes`.
pub struct BytesUninit<'a, T: ?Sized + BlobDyn> {
    marker: PhantomData<fn(&'a mut [u8]) -> &'a [u8]>,
    ptr: *mut T,
}

/// Cursor for reading fields sequentially from a blob's `Bytes`.
pub struct StructCursor<'a, T: ?Sized + BlobDyn> {
    bytes: Bytes<'a, T>,
    idx: usize,
}

// ------ Deref impls -----
impl<'a, T: ?Sized + BlobDyn> Deref for Bytes<'a, T> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        let size = T::try_size(T::metadata(self.ptr)).ok().expect("metadata to be correct");

        unsafe {
            slice::from_raw_parts(self.ptr.cast(), size)
        }
    }
}

impl<'a, T: ?Sized + BlobDyn> Deref for ValidBytes<'a, T> {
    type Target = Bytes<'a, T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a, T: ?Sized + BlobDyn> Deref for BytesUninit<'a, T> {
    type Target = [MaybeUninit<u8>];

    fn deref(&self) -> &Self::Target {
        let size = T::try_size(T::metadata(self.ptr)).ok().expect("metadata to be correct");

        unsafe {
            slice::from_raw_parts(self.ptr.cast(), size)
        }
    }
}

impl<'a, T: ?Sized + BlobDyn> DerefMut for BytesUninit<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let size = T::try_size(T::metadata(self.ptr)).ok().expect("metadata to be correct");

        unsafe {
            slice::from_raw_parts_mut(self.ptr.cast(), size)
        }
    }
}

impl<T: ?Sized + BlobDyn> fmt::Debug for Bytes<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Bytes")
            .field(&&self[..])
            .finish()
    }
}

impl<T: ?Sized + BlobDyn> fmt::Debug for ValidBytes<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ValidBytes")
            .field(&&self[..])
            .finish()
    }
}


impl<'a, T: ?Sized> Bytes<'a, T>
where T: BlobDyn + Pointee
{
    /// Tries to create `Bytes` from a byte slice and metadata, validating the length matches.
    pub fn try_from_slice(slice: &'a [u8], metadata: T::Metadata) -> Result<Self, TryFromSliceError<T::LayoutError>> {
        let expected_len = T::try_size(metadata)
                             .map_err(TryFromSliceError::Metadata)?;

        if slice.len() == expected_len {
            Ok(unsafe {
                Self::new_unchecked(slice.as_ptr().cast(), metadata)
            })
        } else {
            Err(TryFromSliceError::WrongSize)
        }
    }

    /// Creates `Bytes` without checking that the pointer is valid or the length is correct.
    ///
    /// # Safety
    ///
    /// The caller must ensure the pointer is valid for reading `try_size(metadata)` bytes.
    pub unsafe fn new_unchecked(ptr: *const u8, metadata: T::Metadata) -> Self {
        let ptr = T::make_fat_ptr(ptr as *const (), metadata);
        Self {
            marker: PhantomData,
            ptr,
        }
    }

    /// Returns the pointee metadata for this byte buffer.
    pub fn metadata(&self) -> T::Metadata {
        T::metadata(self.ptr)
    }

    /// Creates a `StructCursor` for reading fields sequentially from this byte buffer.
    pub fn struct_fields(self) -> StructCursor<'a, T> {
        StructCursor {
            bytes: self,
            idx: 0,
        }
    }

    /// Marks these bytes as validated, wrapping them in `ValidBytes`.
    pub fn assume_valid(self) -> ValidBytes<'a, T> {
        ValidBytes(self)
    }
}

impl<'a, T: ?Sized + BlobDyn> StructCursor<'a, T> {
    /// Decodes the next field from the struct cursor, advancing the position.
    pub fn decode_field<F: Blob>(&mut self) -> Result<MaybeValid<F>, F::DecodeBytesError> {
        let field_bytes = self.bytes.get(self.idx .. self.idx + F::SIZE)
                                        .expect("overflow");
        let field_bytes = Bytes::<F>::try_from(field_bytes).unwrap();
        let field = F::decode_bytes(field_bytes)?;
        self.idx += F::SIZE;
        Ok(field)
    }

    /// Decodes the next field and immediately trusts the result.
    pub fn trust_field<F: Blob>(&mut self) -> Result<F, F::DecodeBytesError> {
        self.decode_field()
            .map(|maybe| maybe.trust())
    }

    /// Asserts that all bytes have been consumed, returning the original `Bytes`. Panics if bytes remain.
    #[track_caller]
    pub fn assert_done(self) -> Bytes<'a, T> {
        assert_eq!(self.idx, self.bytes.len(), "not all bytes used");
        self.bytes
    }
}

/// Errors returned when constructing `Bytes` or `BytesUninit` from a slice.
#[derive(Debug)]
#[non_exhaustive]
pub enum TryFromSliceError<LayoutError> {
    /// The metadata was invalid for this type.
    Metadata(LayoutError),
    /// The slice length did not match the expected blob size.
    WrongSize,
}

impl<'a, T: Blob> TryFrom<&'a [u8]> for Bytes<'a, T> {
    type Error = TryFromSliceError<Infallible>;

    fn try_from(slice: &'a [u8]) -> Result<Self, Self::Error> {
        Self::try_from_slice(slice, ())
    }
}



impl<'a, T: Blob> TryFrom<&'a mut [u8]> for BytesUninit<'a, T> {
    type Error = TryFromSliceError<Infallible>;

    fn try_from(slice: &'a mut [u8]) -> Result<Self, TryFromSliceError<Infallible>> {
        if slice.len() == T::SIZE {
            Ok(unsafe {
                Self::new_unchecked(slice.as_mut_ptr().cast())
            })
        } else {
            Err(TryFromSliceError::WrongSize)
        }
    }
}

impl<'a, T: Blob> TryFrom<&'a mut [MaybeUninit<u8>]> for BytesUninit<'a, T> {
    type Error = TryFromSliceError<Infallible>;

    fn try_from(slice: &'a mut [MaybeUninit<u8>]) -> Result<Self, TryFromSliceError<Infallible>> {
        if slice.len() == T::SIZE {
            Ok(unsafe {
                Self::new_unchecked(slice.as_mut_ptr().cast())
            })
        } else {
            Err(TryFromSliceError::WrongSize)
        }
    }
}

impl<'a, T: ?Sized + BlobDyn> BytesUninit<'a, T> {
    /// Creates a `BytesUninit` from a mutable byte slice and metadata.
    pub fn from_bytes(slice: &'a mut [u8], metadata: T::Metadata) -> Result<Self, T::LayoutError> {
        let blob_size = T::try_size(metadata)?;
        assert_eq!(slice.len(), blob_size);

        let ptr = T::make_fat_ptr_mut(slice.as_mut_ptr().cast(), metadata);
        unsafe { Ok(Self::new_unchecked(ptr)) }
    }

    /// Creates a `BytesUninit` without validating the pointer or size.
    ///
    /// # Safety
    ///
    /// The caller must ensure the pointer is valid for writing `try_size(metadata)` bytes.
    pub unsafe fn new_unchecked(ptr: *mut T) -> Self {
        Self {
            marker: PhantomData,
            ptr,
        }
    }

    /// Returns the pointee metadata for this buffer.
    pub fn metadata(&self) -> T::Metadata {
        T::metadata(self.ptr)
    }


    /// Initializes with a slice.
    #[track_caller]
    pub fn write_bytes(mut self, src: &[u8]) -> Bytes<'a, T> {
        assert_eq!(self.len(), src.len(), "length mismatch");

        unsafe {
            core::ptr::copy_nonoverlapping(
                src.as_ptr(),
                self.as_mut_ptr().cast::<u8>(),
                self.len()
            );

            Bytes {
                marker: PhantomData,
                ptr: self.ptr,
            }
        }
    }

    /// Begins writing a struct by creating a `WriteStruct` cursor.
    pub fn write_struct(self) -> WriteStruct<'a, T> {
        WriteStruct {
            bytes: self,
            written: 0,
        }
    }
}

/// Cursor for writing fields sequentially into a `BytesUninit` buffer.
pub struct WriteStruct<'a, T: ?Sized + BlobDyn> {
    bytes: BytesUninit<'a, T>,
    written: usize,
}

impl<'a, T: ?Sized + BlobDyn> WriteStruct<'a, T> {
    /// Writes a single field value, advancing the write position.
    #[track_caller]
    pub fn write_field<F: Blob>(mut self, blob: &F) -> Self {
        let field_bytes = self.bytes.get_mut(self.written .. self.written + F::SIZE)
                                    .expect("overflow");
        let field_bytes = BytesUninit::<F>::try_from(field_bytes).unwrap();

        blob.encode_bytes(field_bytes);
        self.written += F::SIZE;
        self
    }

    /// Writes `len` zero bytes as padding, advancing the write position.
    #[track_caller]
    pub fn write_padding(mut self, len: usize) -> Self {
        for b in self.bytes.get_mut(self.written .. self.written + len).expect("overflow") {
            *b = MaybeUninit::new(0);
        }
        self.written += len;
        self
    }

    /// Finishes writing, asserting that exactly all bytes have been written. Panics if bytes remain.
    #[track_caller]
    pub fn done(self) -> Bytes<'a, T> {
        assert_eq!(self.bytes.len(), self.written, "not all bytes written");

        Bytes {
            marker: PhantomData,
            ptr: self.bytes.ptr,
        }
    }
}
