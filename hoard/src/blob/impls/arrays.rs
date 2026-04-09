use super::*;

use std::fmt;

/// Error returned when decoding a fixed size array from bytes fails.
#[derive(Error, Debug)]
#[error("failed to decode array element at index {idx}: {err:?}")]
pub struct DecodeArrayBytesError<E: fmt::Debug, const N: usize> {
    idx: usize,
    err: E,
}

impl<T: Blob, const N: usize> Blob for [T; N] {
    const SIZE: usize = T::SIZE * N;

    type DecodeBytesError = DecodeArrayBytesError<T::DecodeBytesError, N>;

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        let mut dst = dst.write_struct();

        for item in self.iter() {
            dst = dst.write_field(item);
        }

        dst.done()
    }

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let _ = src;
        todo!()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn encode() {
    }
}
