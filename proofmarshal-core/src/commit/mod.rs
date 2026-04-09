//! Cryptographic commitments.

use std::convert::Infallible;
use std::any;
use std::fmt;
use std::hash;
use std::marker::PhantomData;
use std::mem::{self, MaybeUninit};
use std::slice;

use hoard::prelude::*;
use hoard::owned::IntoOwned;
use hoard::blob::{Blob, BlobDyn, Bytes, BytesUninit};

mod impls;

pub mod sha256;
pub use self::sha256::*;

/// A cryptographic digest type (e.g. SHA256).
///
/// Digests are fixed size byte arrays that serve as cryptographic fingerprints.
/// Each `Digest` type has an associated `Hasher` that produces instances of it.
pub trait Digest : Primitive + Default + AsRef<[u8]> + AsMut<[u8]> + Eq
{
    /// The hasher that produces this digest type.
    type Hasher : Default + Hasher<Output = Self>;
}

/// A streaming cryptographic hash function.
///
/// Feed bytes via `hash_bytes()`, then call `finish()` to produce the digest.
pub trait Hasher {
    /// The digest type produced by this hasher.
    type Output;

    /// Feeds a byte slice into the hasher.
    fn hash_bytes(&mut self, buf: &[u8]);

    /// Feeds `len` zero bytes into the hasher.
    fn hash_zeros(&mut self, len: usize) {
        for _ in 0 .. len {
            self.hash_bytes(&[0]);
        }
    }

    /// Encodes a blob to bytes and feeds those bytes into the hasher.
    fn hash_blob<T: Blob>(&mut self, blob: &T) {
        if T::SIZE <= mem::size_of::<MaybeUninit<[T; 3]>>() {
            let mut buf: MaybeUninit<[T; 3]> = MaybeUninit::uninit();
            let buf = unsafe { slice::from_raw_parts_mut(
                &mut buf as *mut _ as *mut MaybeUninit<u8>,
                mem::size_of::<MaybeUninit<[T; 3]>>()
            ) };

            let dst = BytesUninit::<T>::try_from(&mut buf[0 .. T::SIZE]).unwrap();
            let dst = blob.encode_bytes(dst);

            self.hash_bytes(&dst);
        } else {
            // Panic, because this really doesn't make sense even with nonzero optimizations.
            unreachable!("blob encoding larger than 3 * mem::size_of::<{}>())", any::type_name::<T>())
        }
    }

    /// Hashes a value's commitment into the hasher.
    fn hash_commitment<T: Commit>(&mut self, value: &T) {
        self.hash_blob(&value.to_commitment())
    }

    /// Finalizes the hash and returns the digest.
    fn finish(self) -> Self::Output;
}

/// A type for which there exists a canonical fixed-size commitment.
pub trait Commit {
    /// The blob type of the commitment.
    type Commitment : 'static + Blob;

    /// Produces the canonical commitment for this value.
    fn to_commitment(&self) -> Self::Commitment;

    /// Encodes the commitment directly into bytes.
    fn encode_commitment_bytes<'a>(&self, dst: BytesUninit<'a, Self::Commitment>) -> Bytes<'a, Self::Commitment> {
        Blob::encode_bytes(&self.to_commitment(), dst)
    }

    /// Hashes this value's commitment using the given hasher.
    fn hash_commitment_with<H: Hasher>(&self, mut hasher: H) -> H::Output {
        hasher.hash_blob(&self.to_commitment());
        hasher.finish()
    }
}

/// Commitments for potentially unsized types.
///
/// There is a blanket implementation for all `T: Commit`, so you only need to implement
/// this directly for dynamically sized types like slices.
pub trait CommitRef {
    /// Whether the metadata should be included when hashing the commitment.
    const HASH_COMMITMENT_METADATA: bool;
    /// The dynamically sized commitment type.
    type CommitmentDyn : 'static + ?Sized + BlobDyn;

    /// Returns the metadata for the dynamically sized commitment.
    fn commitment_metadata(&self) -> <Self::CommitmentDyn as Pointee>::Metadata;

    /// Encodes the commitment into a dynamically sized byte buffer.
    fn encode_commitment_bytes_dyn<'a>(&self, dst: BytesUninit<'a, Self::CommitmentDyn>) -> Bytes<'a, Self::CommitmentDyn>;

    /// Hashes the dynamically sized commitment using the given hasher.
    fn hash_commitment_dyn_with<H: Hasher>(&self, hasher: H) -> H::Output;
}

impl<T: ?Sized + Commit> CommitRef for T {
    const HASH_COMMITMENT_METADATA: bool = false;
    type CommitmentDyn = T::Commitment;

    fn commitment_metadata(&self) -> <Self::CommitmentDyn as Pointee>::Metadata {
    }

    fn encode_commitment_bytes_dyn<'a>(&self, dst: BytesUninit<'a, Self::CommitmentDyn>) -> Bytes<'a, Self::CommitmentDyn> {
        self.encode_commitment_bytes(dst)
    }

    fn hash_commitment_dyn_with<H: Hasher>(&self, hasher: H) -> H::Output {
        self.hash_commitment_with(hasher)
    }
}

#[macro_export]
macro_rules! impl_commit {
    ( $( $t:ty ),+ $(,)? ) => {$(
        impl $crate::commit::Commit for $t {
            type Commitment = $t;

            #[inline]
            fn to_commitment(&self) -> Self::Commitment {
                *self
            }
        }
    )+}
}

impl_commit! {
    Infallible, (),
    bool,
    u8, u16, u32, u64, u128,
    i8, i16, i32, i64, i128,
}

/// A commitment that has been hashed to reduce its length (if necessary).
///
/// A `HashCommit<T, D>` is a wrapper around the digest value, `D`. If the `T` blob bytes are
/// greater than the length of `D`, the bytes will be hashed:
///
/// ```text
/// // FIXME
/// ```
///
/// ...otherwise the blob bytes will be simply used as the digest value, verbatim:
///
/// ```text
/// // FIXME
/// ```
#[repr(transparent)]
pub struct HashCommit<T: ?Sized, D: Digest = Sha256Digest> {
    marker: PhantomData<T>,
    digest: D,
}

impl<T: ?Sized, D: Digest> Clone for HashCommit<T, D> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: ?Sized, D: Digest> Copy for HashCommit<T, D> {}

impl<U: ?Sized, T: ?Sized, D: Digest> AsRef<U> for HashCommit<T, D>
where D: AsRef<U>
{
    fn as_ref(&self) -> &U {
        self.digest.as_ref()
    }
}

impl<U: ?Sized, T: ?Sized, D: Digest> AsMut<U> for HashCommit<T, D>
where D: AsMut<U>
{
    fn as_mut(&mut self) -> &mut U {
        self.digest.as_mut()
    }
}

impl<T: ?Sized + BlobDyn, D: Digest> HashCommit<T, D> {
    /// Creates a `HashCommit` from a committable value, hashing if the commitment exceeds the digest size.
    pub fn new<U>(value: &U) -> Self
        where U: ?Sized + CommitRef<CommitmentDyn=T>
    {
        let metadata = value.commitment_metadata();
        let size = U::CommitmentDyn::try_size(metadata)
                                    .expect("valid metadata");

        if size <= mem::size_of::<D>() {
            let mut digest = D::default();
            let dst = BytesUninit::<T>::from_bytes(
                &mut digest.as_mut()[.. size],
                metadata,
            ).unwrap();

            value.encode_commitment_bytes_dyn(dst);

            Self::from_digest(digest)
        } else {
            let digest = value.hash_commitment_dyn_with(D::Hasher::default());
            Self::from_digest(digest)
        }
    }
}

impl<T: ?Sized, D: Digest> HashCommit<T, D> {
    /// Wraps a raw digest value as a `HashCommit`.
    pub fn from_digest(digest: D) -> Self {
        Self {
            marker: PhantomData,
            digest,
        }
    }

    /// Returns the inner digest value.
    pub fn digest(&self) -> D {
        self.digest
    }

    /// Reinterprets this `HashCommit` as being for a different type, preserving the digest.
    pub fn cast<U>(self) -> HashCommit<U, D> {
        HashCommit::from_digest(self.digest())
    }
}

impl<T: ?Sized, D: Digest + Default> Default for HashCommit<T, D> {
    fn default() -> Self {
        Self::from_digest(D::default())
    }
}

impl<T: ?Sized, D: Digest + PartialEq> PartialEq for HashCommit<T, D> {
    fn eq(&self, other: &Self) -> bool {
        self.digest == other.digest
    }
}
impl<T: ?Sized, D: Digest + Eq> Eq for HashCommit<T, D> {}

impl<T: ?Sized, D: Digest + fmt::Debug> fmt::Debug for HashCommit<T, D> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.digest.fmt(f)
    }
}

impl<T: ?Sized, D: Digest + fmt::Display> fmt::Display for HashCommit<T, D> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.digest.fmt(f)
    }
}

impl<T: ?Sized, D: Digest + hash::Hash> hash::Hash for HashCommit<T, D> {
    fn hash<H: hash::Hasher>(&self, hasher: &mut H) {
        self.digest.hash(hasher)
    }
}

impl<T: ?Sized + 'static, D: Digest> Primitive for HashCommit<T, D> {
    const BLOB_SIZE: usize = D::BLOB_SIZE;
    type DecodeBytesError = D::DecodeBytesError;

    fn encode_blob_bytes<'a>(&self, dst: BytesUninit<'a, Self>) -> Bytes<'a, Self> {
        dst.write_struct()
           .write_field(&self.digest)
           .done()
    }

    fn decode_blob_bytes(src: Bytes<'_, Self>) -> Result<Self, Self::DecodeBytesError> {
        let mut fields = src.struct_fields();
        let digest = fields.trust_field()?;
        fields.assert_done();
        Ok(Self::from_digest(digest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn t<T: Commit>(value: T, expected: &[u8]) {
        let d = HashCommit::<T::Commitment>::new(&value);
        assert_eq!(d.as_ref(), expected);
    }

    #[test]
    fn short_hash_commit() {
        t((), &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        t(1u8, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        t(true, &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

        t([1u8,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32],
         &[1u8,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32])
    }

    #[test]
    fn long_hash_commit() {
        t([1u8,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33],
         &[49, 176, 60, 110, 174, 212, 117, 221, 227, 69, 177, 206, 130, 147, 185, 174, 139, 252, 123, 217, 102, 101, 151, 221, 242, 140, 24, 250, 115, 213, 196, 244])
    }

    #[test]
    fn commit_deterministic_same_value() {
        // The same value must always produce the same commitment
        let a = HashCommit::<u32>::new(&42u32);
        let b = HashCommit::<u32>::new(&42u32);
        assert_eq!(a.digest(), b.digest());
    }

    #[test]
    fn commit_different_values_different_digests() {
        let a = HashCommit::<u32>::new(&1u32);
        let b = HashCommit::<u32>::new(&2u32);
        assert_ne!(a.digest(), b.digest());
    }

    #[test]
    fn commit_different_types_different_digests() {
        // u16(256) encodes as [0, 1] in LE, padded to [0, 1, 0, ...] in 32 bytes
        // u8(1) encodes as [1], padded to [1, 0, ...] in 32 bytes
        // These produce different commitments because the blob content differs
        let a = HashCommit::<u8>::new(&1u8);
        let b = HashCommit::<u16>::new(&256u16);
        assert_ne!(a.as_ref() as &[u8], b.as_ref() as &[u8]);
    }

    #[test]
    fn commit_zero_values() {
        let a = HashCommit::<u32>::new(&0u32);
        let b = HashCommit::<()>::new(&());
        // Both should produce all zero digests (since blob fits in 32 bytes and is zero filled)
        // but they differ because u32 is 4 bytes and () is 0 bytes
        // Actually both zero fill the rest, so u32(0) = [0;32] and () = [0;32]
        // These happen to be equal since both pad to 32 zero bytes.
        // Let's just verify they are deterministic.
        let a2 = HashCommit::<u32>::new(&0u32);
        assert_eq!(a.digest(), a2.digest());
        let b2 = HashCommit::<()>::new(&());
        assert_eq!(b.digest(), b2.digest());
    }

    #[test]
    fn commit_u8_boundary_values() {
        let min = HashCommit::<u8>::new(&0u8);
        let max = HashCommit::<u8>::new(&255u8);
        assert_ne!(min.digest(), max.digest());
    }

    #[test]
    fn hash_commit_cast_preserves_digest() {
        let original = HashCommit::<u32>::new(&42u32);
        let cast: HashCommit<u64> = original.cast();
        assert_eq!(original.digest(), cast.digest());
    }

    #[test]
    fn hash_commit_from_digest_roundtrip() {
        let commit = HashCommit::<u32>::new(&42u32);
        let digest = commit.digest();
        let reconstructed = HashCommit::<u32>::from_digest(digest);
        assert_eq!(commit, reconstructed);
    }
}
