//! Traits for working with unsized types.

use core::borrow::Borrow;
use core::ptr;
use core::mem::ManuallyDrop;

pub mod refown;
pub use self::refown::RefOwn;

pub mod take;
pub use self::take::Take;

pub mod refs;
pub use self::refs::Ref;

/// Conversion from a potentially unsized type to its owned form.
///
/// For sized types, `Owned = Self`. For slices, `Owned = Vec<T>`.
/// This trait enables zone pointers to transfer ownership of dynamically sized data.
pub trait IntoOwned {
    /// The owned form of this type.
    type Owned : Borrow<Self> + Take<Self>;

    /// Converts an owned reference into the owned form.
    fn into_owned(this: RefOwn<'_, Self>) -> Self::Owned;
}

impl<T> IntoOwned for T {
    type Owned = Self;

    fn into_owned(this: RefOwn<'_, Self>) -> Self::Owned {
        let this = ManuallyDrop::new(this);

        unsafe {
            ptr::read(&**this)
        }
    }
}

impl<T> IntoOwned for [T] {
    type Owned = Vec<T>;

    fn into_owned(this: RefOwn<'_, Self>) -> Vec<T> {
        let mut r = Vec::with_capacity(this.len());

        let this: &mut [T] = RefOwn::leak(this);

        // SAFETY: since we've leaked the source slice, destructors won't run, making it safe for
        // the Vec to take ownership.
        unsafe {
            ptr::copy_nonoverlapping(this.as_ptr(), r.as_mut_ptr(), this.len());
            r.set_len(this.len());
        }
        r
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn slice_into_owned() {
        // FIXME: actually count # of drops
        let slice = [Box::new(0), Box::new(1), Box::new(2)];
        let mut slice = ManuallyDrop::new(slice);
        let slice: &mut [Box<usize>] = &mut slice[..];

        // SAFETY: can take ownership because of ManuallyDrop
        let slice = unsafe { RefOwn::new_unchecked(slice) };

        let v: Vec<Box<usize>> = IntoOwned::into_owned(slice);

        for i in 0 .. v.len() {
            assert_eq!(&*v[i], &i);
        }
    }
}
