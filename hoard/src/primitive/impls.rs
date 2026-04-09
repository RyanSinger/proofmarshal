use super::*;

use thiserror::Error;

use std::convert::{Infallible, TryFrom};
use std::mem;
use std::num;

impl Primitive for Infallible {
    const BLOB_SIZE: usize = 0;
    type DecodeBytesError = Infallible;

    #[inline(always)]
    fn encode_blob_bytes<'a>(&self, _: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        match *self {}
    }

    #[inline(always)]
    fn decode_blob_bytes(_blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
        panic!()
    }
}

impl Primitive for () {
    const BLOB_SIZE: usize = 0;
    type DecodeBytesError = Infallible;

    #[inline(always)]
    fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_bytes(&[])
    }

    #[inline(always)]
    fn decode_blob_bytes(_blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
        Ok(().into())
    }
}

/// Error returned when a byte value other than 0 or 1 is decoded as a `bool`.
#[derive(Error, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[error("invalid boolean byte value (expected 0 or 1)")]
pub struct DecodeBoolError;

impl Primitive for bool {
    const BLOB_SIZE: usize = 1;
    type DecodeBytesError = DecodeBoolError;

    #[inline(always)]
    fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_bytes(&[if *self { 1 } else { 0 }])
    }

    #[inline(always)]
    fn decode_blob_bytes(blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
        match blob[0] {
            0 => Ok(false.into()),
            1 => Ok(true.into()),
            _ => Err(DecodeBoolError),
        }
    }
}

macro_rules! impl_ints {
    ($($t:ty,)+) => {$(
        impl Primitive for $t {
            const BLOB_SIZE: usize = mem::size_of::<$t>();
            type DecodeBytesError = Infallible;

            #[inline(always)]
            fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
                dst.write_bytes(&self.to_le_bytes())
            }

            #[inline(always)]
            fn decode_blob_bytes(blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
                let buf = TryFrom::try_from(&*blob).unwrap();
                Ok(Self::from_le_bytes(buf))
            }
        }
    )+}
}

static_assertions::assert_eq_size!(u64, usize);

impl_ints! {
    usize,
    u8, u16, u32, u64, u128,
    i8, i16, i32, i64, i128,
}

/// Error returned when a `NonZero*` integer type is decoded from a zero value.
#[derive(Error, Debug)]
#[non_exhaustive]
#[error("non-zero integer decoded as zero")]
pub struct DecodeNonZeroIntError;

macro_rules! impl_nonzero_ints {
    ($($n:ty => $t:ty, )+) => {$(
        impl Primitive for $t {
            const BLOB_SIZE: usize = mem::size_of::<$t>();
            type DecodeBytesError = DecodeNonZeroIntError;

            #[inline(always)]
            fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
                dst.write_bytes(&self.get().to_le_bytes())
            }

            #[inline(always)]
            fn decode_blob_bytes(blob: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
                let buf: [u8; mem::size_of::<$t>()] = TryFrom::try_from(&*blob).unwrap();

                Self::new(<$n>::from_le_bytes(buf)).ok_or(DecodeNonZeroIntError)
            }
        }
    )+}
}

impl_nonzero_ints! {
    u8 => num::NonZeroU8, u16 => num::NonZeroU16, u32 => num::NonZeroU32, u64 => num::NonZeroU64, u128 => num::NonZeroU128,
    i8 => num::NonZeroI8, i16 => num::NonZeroI16, i32 => num::NonZeroI32, i64 => num::NonZeroI64, i128 => num::NonZeroI128,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob::Blob;

    macro_rules! test_blob_round_trip {
        ($name:ident, $t:ty, $val:expr) => {
            #[test]
            fn $name() {
                let original: $t = $val;
                let bytes = original.to_blob_bytes();
                assert_eq!(bytes.len(), <$t as Blob>::SIZE);
                let dst = crate::blob::Bytes::try_from(bytes.as_slice()).unwrap();
                let decoded = <$t as Blob>::decode_bytes(dst).unwrap().trust();
                assert_eq!(original, decoded);
            }
        };
    }

    test_blob_round_trip!(blob_round_trip_u8, u8, 0x42);
    test_blob_round_trip!(blob_round_trip_u16, u16, 0x1234);
    test_blob_round_trip!(blob_round_trip_u32, u32, 0xDEAD_BEEF);
    test_blob_round_trip!(blob_round_trip_u64, u64, 0x0102_0304_0506_0708);
    test_blob_round_trip!(blob_round_trip_i8, i8, -42);
    test_blob_round_trip!(blob_round_trip_i16, i16, -1234);
    test_blob_round_trip!(blob_round_trip_i32, i32, -99999);
    test_blob_round_trip!(blob_round_trip_i64, i64, -1);
    test_blob_round_trip!(blob_round_trip_bool_true, bool, true);
    test_blob_round_trip!(blob_round_trip_bool_false, bool, false);
    test_blob_round_trip!(blob_round_trip_unit, (), ());

    #[test]
    fn blob_u16_little_endian() {
        let val: u16 = 0x1234;
        let bytes = val.to_blob_bytes();
        assert_eq!(bytes, vec![0x34, 0x12]);
    }

    #[test]
    fn blob_u32_little_endian() {
        let val: u32 = 0xDEAD_BEEF;
        let bytes = val.to_blob_bytes();
        assert_eq!(bytes, vec![0xEF, 0xBE, 0xAD, 0xDE]);
    }

    #[test]
    fn decode_bool_invalid() {
        let bytes = vec![2u8];
        let dst = crate::blob::Bytes::try_from(bytes.as_slice()).unwrap();
        let result = <bool as Blob>::decode_bytes(dst);
        assert!(result.is_err());
    }
}
