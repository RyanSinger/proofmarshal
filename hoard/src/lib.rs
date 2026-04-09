//! Low level serialization and pointer abstraction for zone generic data structures.
//!
//! `hoard` provides the foundational traits and types that allow data structures to be
//! serialized, deserialized, and stored in different backends (heap, disk, network) without
//! changing the data structure definition.
//!
//! # Key Traits
//!
//! * [`Blob`](blob::Blob) / [`BlobDyn`](blob::BlobDyn): Fixed size binary serialization.
//! * [`Load`](load::Load) / [`LoadRef`](load::LoadRef): Deserialization from blob form.
//! * [`Save`](save::Save) / [`SavePoll`](save::SavePoll): Serialization via a polling mechanism.
//! * [`Ptr`](ptr::Ptr) / [`PtrClean`](ptr::PtrClean): Copy on write pointer traits.
//! * [`Zone`](ptr::Zone): Abstracts over storage backends.
//! * [`Primitive`](primitive::Primitive): Marker for `Copy` types with no internal pointers.
//!
//! # Key Types
//!
//! * [`Bag<T, P>`](bag::Bag): Owns data behind a zone pointer (like `Box` but zone aware).
//! * [`MaybeValid<T>`](validate::MaybeValid): Wraps data that may not be validated yet.
//! * [`Heap`](ptr::heap::Heap): Heap allocator zone implementation.
//! * [`Key<M>`](ptr::key::Key): Key based pointer for data lookup with offset support.

#![feature(never_type)]
#![feature(unwrap_infallible)]
#![feature(arbitrary_self_types)]

/// Traits and types for working with unsized types, borrowed/owned references, and ownership transfer.
pub mod owned;

/// Validation primitives, including the `MaybeValid` wrapper.
pub mod validate;

/// Custom pointer metadata for fat pointers (the `Pointee` trait).
pub mod pointee;

/// Fixed size binary serialization (`Blob`, `BlobDyn`, `Bytes`, `BytesUninit`).
pub mod blob;

/// Copy on write pointer traits and zone implementations (`Ptr`, `PtrClean`, `Heap`, `Key`).
pub mod ptr;

/// Deserialization of data behind zone pointers (`Load`, `LoadRef`).
pub mod load;

/// Serialization of data into zones (`Save`, `SavePoll`, `Saver`).
pub mod save;

/// Serialization of `Copy` types that never contain internal pointers.
pub mod primitive;

/// A `Box` equivalent for data behind zone pointers.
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
        save::{
            Save, SavePoll, Saver,
        },
        validate::MaybeValid,
    };
}
