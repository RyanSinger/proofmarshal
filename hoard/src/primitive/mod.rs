//! Serialization of types that never have internal pointers.

use std::convert::Infallible;
use std::marker::PhantomData;

use crate::blob::*;
use crate::load::Load;
use crate::save::{Save, SavePoll, Saver};

pub mod impls;

/// A `Copy` type with no internal pointers that can be serialized to a fixed size blob.
///
/// Implement this trait instead of `Blob` + `Load` + `Save` separately for simple
/// value types like integers, booleans, and fixed size byte arrays. The blanket
/// implementations will derive `Blob`, `Load`, and `Save` automatically.
pub trait Primitive : 'static + Copy {
    /// The error type returned when decoding fails.
    type DecodeBytesError : 'static + std::error::Error + Send;
    /// The fixed size (in bytes) of the serialized form.
    const BLOB_SIZE: usize;

    /// Encodes this value into the provided uninitialized byte buffer.
    fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self>;
    /// Decodes a value from a byte buffer.
    fn decode_blob_bytes(blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError>;
}

impl<T: Primitive> Blob for T {
    const SIZE: usize = T::BLOB_SIZE;
    type DecodeBytesError = T::DecodeBytesError;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        self.encode_blob_bytes(dst)
    }

    fn decode_bytes(blob: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        Self::decode_blob_bytes(blob)
            .map(|this| this.into())
    }
}

impl<T: Primitive> Load for T {
    type PtrClean = Infallible;
    type Zone = ();
    type Blob = Self;

    fn load_maybe_valid(this: MaybeValid<&Self>, _: &()) -> MaybeValid<Self> {
        this.trust().clone().into()
    }
}

impl<Q, T: Primitive> Save<Q> for T {
    type SavePoll = PrimitiveSavePoll<Q, T>;
    type DstBlob = T;

    fn init_save(&self) -> Self::SavePoll {
        PrimitiveSavePoll {
            marker: PhantomData,
            value: *self,
        }
    }
}

/// In progress save operation for a `Primitive` value. Always immediately ready.
#[derive(Debug)]
#[repr(transparent)]
pub struct PrimitiveSavePoll<Q, T> {
    marker: PhantomData<fn(Q)>,
    value: T,
}

impl<Q, T: Primitive> SavePoll for PrimitiveSavePoll<Q, T> {
    type SrcPtr = Infallible;
    type DstPtr = Q;
    type DstBlob = T;

    fn save_poll<S>(&mut self, _saver: &mut S) -> Result<(), S::Error>
        where S: Saver
    {
        Ok(())
    }

    fn encode_blob(&self) -> Self::DstBlob {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob::Blob;
    use crate::validate::MaybeValid;

    #[test]
    fn primitive_save_encode_u32() {
        let val: u32 = 42;
        let poll = <u32 as Save<Infallible>>::init_save(&val);
        let blob = SavePoll::encode_blob(&poll);
        assert_eq!(blob, 42u32);
    }

    #[test]
    fn save_load_round_trip_u8() {
        let original: u8 = 0xFF;
        let poll = <u8 as Save<Infallible>>::init_save(&original);
        let saved_blob = SavePoll::encode_blob(&poll);
        let loaded = <u8 as Load>::load(&saved_blob, &());
        assert_eq!(original, loaded);
    }

    #[test]
    fn save_load_round_trip_u64() {
        let original: u64 = 0x0102_0304_0506_0708;
        let poll = <u64 as Save<Infallible>>::init_save(&original);
        let saved_blob = SavePoll::encode_blob(&poll);
        let loaded = <u64 as Load>::load(&saved_blob, &());
        assert_eq!(original, loaded);
    }

    #[test]
    fn maybe_valid_trust() {
        let val = 42u32;
        let mv = MaybeValid::new(val);
        assert_eq!(mv.trust(), 42);
    }

    #[test]
    fn maybe_valid_trust_ref() {
        let val = 42u32;
        let mv = MaybeValid::new(&val);
        assert_eq!(*mv.trust_ref(), &42);
    }

    #[test]
    fn maybe_valid_from_and_trust() {
        let mv: MaybeValid<u32> = 99u32.into();
        assert_eq!(mv.trust(), 99);
    }
}
