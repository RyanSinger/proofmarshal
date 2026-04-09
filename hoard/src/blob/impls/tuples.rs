use std::convert::Infallible;
use std::error::Error;

use thiserror::Error;

use super::*;

/// Errors that can occur when decoding a tuple from bytes, parameterized by each element's error type.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DecodeTupleBytesError<
    T0: Error,
    T1: Error = Infallible,
    T2: Error = Infallible,
    T3: Error = Infallible,
    T4: Error = Infallible,
    T5: Error = Infallible,
    T6: Error = Infallible,
    T7: Error = Infallible,
    T8: Error = Infallible,
    T9: Error = Infallible,
    T10: Error = Infallible,
    T11: Error = Infallible,
> {
    #[error("failed to decode tuple element 0")]
    T0(T0),
    #[error("failed to decode tuple element 1")]
    T1(T1),
    #[error("failed to decode tuple element 2")]
    T2(T2),
    #[error("failed to decode tuple element 3")]
    T3(T3),
    #[error("failed to decode tuple element 4")]
    T4(T4),
    #[error("failed to decode tuple element 5")]
    T5(T5),
    #[error("failed to decode tuple element 6")]
    T6(T6),
    #[error("failed to decode tuple element 7")]
    T7(T7),
    #[error("failed to decode tuple element 8")]
    T8(T8),
    #[error("failed to decode tuple element 9")]
    T9(T9),
    #[error("failed to decode tuple element 10")]
    T10(T10),
    #[error("failed to decode tuple element 11")]
    T11(T11),
}

macro_rules! impl_tuple {
    ( $($name:ident,)+ ) => {
        #[allow(non_snake_case)]
        impl<$($name: Blob),+ > Blob for ($($name,)+) {
            const SIZE: usize = 0 $(+ <$name as Blob>::SIZE )+;

            type DecodeBytesError = DecodeTupleBytesError<$(<$name as Blob>::DecodeBytesError,)+>;

            fn encode_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
                let ($(ref $name,)+) = self;

                let mut dst = dst.write_struct();

                $(
                    dst = dst.write_field($name);
                )+

                dst.done()
            }

            fn decode_bytes(blob: Bytes<'_, Self>) -> Result<MaybeValid<Self>, Self::DecodeBytesError> {
                let mut fields = blob.struct_fields();

                $(
                    let $name = fields.trust_field::<$name>().map_err(DecodeTupleBytesError::$name)?;
                )+

                fields.assert_done();

                Ok(MaybeValid::from(( $($name,)+ )))
            }
        }
    }
}

macro_rules! peel {
    //( $name:ident ) => ();
    ($name:ident, $( $rest_name:ident,)* ) => (tuple! { $( $rest_name, )* })
}

macro_rules! reverse {
    ([] $($reversed:ident)*) => {
        impl_tuple!( $( $reversed, )* );
    };
    ([$first:ident $($rest:ident)*] $($reversed:tt)*) => {
        reverse!([$($rest)*] $first $($reversed)*);  // recursion
    };
}

macro_rules! tuple {
    () => ();
    ( $($name:ident,)+ ) => {
        reverse!([ $( $name )+ ]);
        peel! { $($name,)+ }
    }
}

tuple! ( T11, T10, T9, T8, T7, T6, T5, T4, T3, T2, T1, T0, );

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[test]
    fn encode_bytes() {
        #[track_caller]
        fn t<T: Blob>(value: T, expected: &[u8]) {
            let actual = value.to_blob_bytes();
            assert_eq!(actual, expected);
        }

        t(((),), &[]);
        t((1u8,), &[1]);
        t((0x12u8, 0x3456u16, true),
         &[0x12,
           0x56,
           0x34,
           0x01,
         ]);
    }

    #[test]
    fn decode_bytes() {
        #[track_caller]
        fn t<T: Blob + Eq + fmt::Debug>(buf: &[u8], expected: T) {
            let buf = Bytes::<T>::try_from(buf).unwrap();
            let actual = T::decode_bytes(buf).unwrap().trust();
            assert_eq!(actual, expected);
        }

        t(&[], ());
        t(&[42], (42u8,));
        t(&[42, 0, 0], (42u8, None::<u8>));

        #[track_caller]
        fn e<T: Blob + fmt::Debug>(buf: &[u8], expected: T::DecodeBytesError)
            where T::DecodeBytesError: fmt::Debug + Eq
        {
            let buf = Bytes::<T>::try_from(buf).unwrap();
            let actual = T::decode_bytes(buf).unwrap_err();
            assert_eq!(actual, expected);
        }

        use crate::primitive::impls::DecodeBoolError;

        e::<(bool,)>(&[3], DecodeTupleBytesError::T0(DecodeBoolError));
        e::<(bool,bool)>(&[1,3], DecodeTupleBytesError::T1(DecodeBoolError));
    }
}
