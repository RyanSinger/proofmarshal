use super::*;

/// Errors that can occur when decoding an `Option` from bytes.
#[derive(Error, Debug)]
pub enum DecodeOptionBytesError<E: std::fmt::Debug> {
    #[error("invalid option discriminant byte (expected 0 or 1)")]
    Discriminant,
    #[error("non-zero padding in None variant")]
    Padding,
    #[error("failed to decode option value: {0:?}")]
    Value(E),
}

impl<T: Blob> Blob for Option<T> {
    const SIZE: usize = 1 + T::SIZE;

    type DecodeBytesError = DecodeOptionBytesError<T::DecodeBytesError>;

    fn decode_bytes(src: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
        let mut fields = src.struct_fields();

        match fields.trust_field::<u8>().unwrap() {
            0 => {
                // FIXME: check padding
                Ok(MaybeValid::from(None))
            },
            1 => {
                let inner = fields.trust_field::<T>().map_err(DecodeOptionBytesError::Value)?;
                Ok(MaybeValid::from(Some(inner)))
            },
            _ => Err(DecodeOptionBytesError::Discriminant),
        }
    }

    fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        let dst = dst.write_struct();
        match self {
            None => {
                dst.write_field(&0u8)
                   .write_padding(T::SIZE)
                   .done()
            },
            Some(inner) => {
                dst.write_field(&1u8)
                   .write_field(inner)
                   .done()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test() {
        let opt: Option<u8> = Some(23);
        assert_eq!(opt.to_blob_bytes(), &[1,23]);
    }
}
