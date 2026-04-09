//! Marshalling of merkelized cryptographic proofs - what the cool kids call "blockchain".

#![feature(arbitrary_self_types)]
#![feature(never_type)]
#![feature(unwrap_infallible)]

pub mod commit;
pub mod hashbag;

pub mod collections;

// FIXME: this shouldn't be public
#[doc(hidden)]
#[macro_export]
macro_rules! unreachable_unchecked {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) {
            panic!($($arg)*)
        } else {
            ::core::hint::unreachable_unchecked()
        }
    }
}
