#![feature(never_type)]
#![feature(unwrap_infallible)]
#![feature(arbitrary_self_types)]

pub mod owned;

pub mod validate;

pub mod pointee;
pub mod blob;

pub mod ptr;

pub mod load;
pub mod save;

pub mod primitive;
pub mod bag;

/// Common types and traits needed by almost all users of this crate.
pub mod prelude {
    pub use super::{
        bag::Bag,
        blob::{
            Blob,
        },
        pointee::Pointee,
        ptr::{
            AsZone,
            Ptr,
            TryGet, TryGetMut,
            Get, GetMut,
            heap::Heap,
            key::{
                Key, KeyMut,
            },
        },
        primitive::Primitive,
        load::{
            Load, LoadRef,
        },
        validate::MaybeValid,
    };
}
