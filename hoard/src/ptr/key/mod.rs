use std::convert::Infallible;
use std::error;
use std::mem::ManuallyDrop;

use super::*;

pub mod offset;
pub use self::offset::Offset;

pub mod map;
pub use self::map::Map;

/// A clean (read only) pointer that references data in a `Map` by key.
///
/// `Key` combines a lookup key with a reference to the map that holds the data.
/// It implements `PtrClean`, meaning it requires no deallocation.
/// Use it to load data from byte slices, files, or other map implementations.
#[derive(Debug)]
pub struct Key<'a, M: ?Sized, K = <M as Map>::Key> {
    key: K,
    map: &'a M,
}

impl<'a, M: ?Sized, K: Copy> Clone for Key<'a, M, K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<'a, M: ?Sized, K: Copy> Copy for Key<'a, M, K> {}

impl<'a, M: ?Sized, K> From<Infallible> for Key<'a, M, K> {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl<'a, M: ?Sized + Map> PtrClean for Key<'a, M> {
    type Zone = &'a M;
    type Blob = M::Key;

    fn zone(&self) -> Self::Zone {
        self.map
    }

    fn to_blob(self) -> Self::Blob {
        self.key
    }

    fn from_blob(key: Self::Blob, map: &Self::Zone) -> Self {
        Self {
            key,
            map: *map,
        }
    }
}

impl<'a, M: ?Sized + Map> TryGet for Key<'a, M> {
    type Error = Error<M::Id, M::Error>;

    unsafe fn try_get<T: ?Sized>(&self, metadata: T::Metadata) -> Result<MaybeValid<Ref<T>>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        self.map.get_blob_with(self.key, metadata, |bytes| {
            T::load_owned_from_bytes(bytes, (&self.map).as_zone())
        }).map_err(|err| Error::from_zone_error(self.map.id(), err))?
          .map_err(|err| Error::from_decode_error(self.map.id(), err))
          .map(|owned| {
              MaybeValid::from(Ref::Owned(owned.trust()))
          })
    }

    unsafe fn try_take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        self.try_get::<T>(metadata).map(|r| {
            if let Ref::Owned(owned) = r.trust() {
                owned.take_unsized(|ref_t: RefOwn<T>|
                    f(MaybeValid::from(ref_t))
                )
            } else {
                unreachable!()
            }
        })
    }
}

impl<'a, M: ?Sized + Map> Get for Key<'a, M> {
    unsafe fn get<T: ?Sized>(&self, metadata: T::Metadata) -> MaybeValid<Ref<T>>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        self.try_get::<T>(metadata)
            .expect("fixme")
    }

    unsafe fn take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> R
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        self.try_take_then(metadata, f)
            .expect("fixme")
    }
}

/// A mutable pointer that holds either a `Key` (clean, read only) or a `Heap` (dirty, writable).
///
/// `KeyMut` implements copy on write semantics. Data starts as a `Key` referencing
/// external storage. On the first mutable access, the data is loaded into a `Heap`
/// allocation. Subsequent reads and writes use the heap copy.
#[derive(Debug)]
pub enum KeyMut<'a, M: ?Sized, K = <M as Map>::Key> {
    /// Clean state: data is in the map.
    Key(Key<'a, M, K>),
    /// Dirty state: data has been copied to the heap.
    Heap(Heap),
}

impl<M: ?Sized, K> From<Infallible> for KeyMut<'_, M, K> {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

impl<'a, M: ?Sized, K> From<Key<'a, M, K>> for KeyMut<'a, M, K> {
    fn from(key: Key<'a, M, K>) -> Self {
        KeyMut::Key(key)
    }
}

impl<M: ?Sized, K> Default for KeyMut<'_, M, K> {
    fn default() -> Self {
        KeyMut::Heap(Heap::default())
    }
}

impl<'a, M: ?Sized + Map> Ptr for KeyMut<'a, M> {
    type Zone = &'a M;
    type Blob = M::Key;
    type Clean = Key<'a, M>;

    fn from_clean(key: Self::Clean) -> Self {
        KeyMut::Key(key)
    }

    unsafe fn dealloc<T: ?Sized + Pointee>(&mut self, metadata: T::Metadata) {
        match self {
            KeyMut::Key(_) => {},
            KeyMut::Heap(ptr) => ptr.dealloc::<T>(metadata),
        }
    }

    unsafe fn try_get_dirty<T: ?Sized + Pointee>(&self, metadata: T::Metadata) -> Result<MaybeValid<&T>, Self::Clean> {
        match self {
            KeyMut::Key(key) => Err(*key),
            KeyMut::Heap(ptr) => Ok(ptr.try_get_dirty::<T>(metadata).unwrap()),
        }
    }

    unsafe fn try_get_dirty_mut<T: ?Sized + Pointee>(&mut self, metadata: T::Metadata) -> Result<MaybeValid<&mut T>, Self::Clean> {
        match self {
            KeyMut::Key(key) => Err(*key),
            KeyMut::Heap(ptr) => Ok(ptr.try_get_dirty_mut::<T>(metadata).unwrap()),
        }
    }

    unsafe fn try_take_dirty_then<T: ?Sized + Pointee, F, R>(self, metadata: T::Metadata, f: F) -> Result<R, Self::Clean>
        where F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        todo!()
    }

    fn alloc<T: ?Sized + Pointee>(src: impl Take<T>) -> Bag<T, Self> {
        let bag: Bag<T, Heap> = Heap::alloc(src);
        let (ptr, metadata) = bag.into_raw_parts();
        unsafe {
            Bag::from_raw_parts(KeyMut::Heap(ptr), metadata)
        }
    }
}

impl<'a, M: ?Sized + Map> TryGet for KeyMut<'a, M> {
    type Error = Error<M::Id, M::Error>;

    unsafe fn try_get<T: ?Sized>(&self, metadata: T::Metadata) -> Result<MaybeValid<Ref<T>>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        match self {
            KeyMut::Key(key) => key.try_get::<T>(metadata),
            KeyMut::Heap(ptr) => Ok(ptr.try_get_dirty::<T>(metadata).unwrap().into()),
        }
    }

    unsafe fn try_take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> Result<R, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        match self {
            KeyMut::Key(key) => key.try_take_then(metadata, f),
            KeyMut::Heap(ptr) => Ok(ptr.try_take_dirty_then(metadata, f).unwrap()),
        }
    }
}

impl<'a, M: ?Sized + Map> Get for KeyMut<'a, M> {
    unsafe fn get<T: ?Sized>(&self, metadata: T::Metadata) -> MaybeValid<Ref<T>>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        self.try_get::<T>(metadata)
            .expect("fixme")
    }

    unsafe fn take_then<T: ?Sized, F, R>(self, metadata: T::Metadata, f: F) -> R
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
              F: FnOnce(MaybeValid<RefOwn<T>>) -> R
    {
        self.try_take_then(metadata, f)
            .expect("fixme")
    }
}


impl<'a, M: ?Sized + Map> KeyMut<'a, M> {
    unsafe fn try_make_dirty<T: ?Sized>(&mut self, key: Key<'a, M>, metadata: T::Metadata)
        -> Result<MaybeValid<&mut T>, Error<M::Id, M::Error>>
        where T: LoadRef,
              &'a M: AsZone<T::Zone>,
    {
        let owned: T::Owned = key.try_take::<T>(metadata)?.trust();
        let bag: Bag<T, Heap> = Heap::alloc(owned);
        let (ptr, _metadata) = bag.into_raw_parts();
        *self = Self::Heap(ptr);
        self.try_get_mut::<T>(metadata)
    }
}

impl<'a, M: ?Sized + Map> TryGetMut for KeyMut<'a, M> {
    unsafe fn try_get_mut<T: ?Sized>(&mut self, metadata: T::Metadata) -> Result<MaybeValid<&mut T>, Self::Error>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        match *self {
            KeyMut::Heap(ref mut ptr) => Ok(ptr.try_get_dirty_mut::<T>(metadata).unwrap()),
            KeyMut::Key(key) => self.try_make_dirty::<T>(key, metadata),
        }
    }
}

impl<'a, M: ?Sized + Map> GetMut for KeyMut<'a, M> {
    unsafe fn get_mut<T: ?Sized>(&mut self, metadata: T::Metadata) -> MaybeValid<&mut T>
        where T: LoadRef,
              Self::Zone: AsZone<T::Zone>,
    {
        self.try_get_mut::<T>(metadata)
            .expect("fixme")
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn key() {
        let map: &[u8] = &[];

        let key = Key::from_blob(Offset::new(0), &map);
        let r = unsafe { key.try_get::<()>(()).unwrap().trust() };
        assert_eq!(r, &());

        let key = Key::from_blob(Offset::new(0), &map);
        let err = unsafe { key.try_get::<u8>(()).unwrap_err() };
        assert_eq!(err.zone_id(), &map.id());
        assert!(matches!(err.kind(), ErrorKind::Zone(_)));

        let map: &[u8] = &[0x12, 0x34, 0x56, 0x78];
        let key = Key::from_blob(Offset::new(0), &map);
        let r = unsafe { key.try_get::<u32>(()).unwrap().trust() };
        assert_eq!(r, &0x78563412);
    }

    #[test]
    fn keymut() {
        let bag: Bag<u8, KeyMut<[u8]>> = KeyMut::alloc(42u8);
        dbg!(bag.get());
    }

    #[test]
    fn key_offset_u16_access() {
        // Store a u16 in a byte slice and retrieve it via Key
        let map: &[u8] = &[0x34, 0x12]; // little endian 0x1234
        let key = Key::from_blob(Offset::new(0), &map);
        let r = unsafe { key.try_get::<u16>(()).unwrap().trust() };
        assert_eq!(r, &0x1234u16);
    }

    #[test]
    fn key_offset_nonzero_start() {
        // Access data at a non-zero offset in the map
        let map: &[u8] = &[0xFF, 0xFF, 0x42];
        let key = Key::from_blob(Offset::new(2), &map);
        let r = unsafe { key.try_get::<u8>(()).unwrap().trust() };
        assert_eq!(r, &0x42u8);
    }

    #[test]
    fn key_offset_out_of_bounds_errors() {
        let map: &[u8] = &[0x01, 0x02];
        let key = Key::from_blob(Offset::new(10), &map);
        let err = unsafe { key.try_get::<u8>(()) };
        assert!(err.is_err());
    }

    #[test]
    fn key_offset_u32_at_offset() {
        let map: &[u8] = &[0x00, 0x00, 0x78, 0x56, 0x34, 0x12];
        let key = Key::from_blob(Offset::new(2), &map);
        let r = unsafe { key.try_get::<u32>(()).unwrap().trust() };
        assert_eq!(r, &0x12345678u32);
    }

    #[test]
    fn keymut_alloc_and_get() {
        let bag: Bag<u32, KeyMut<[u8]>> = KeyMut::alloc(12345u32);
        let value = bag.try_get_dirty().ok().unwrap();
        assert_eq!(*value, 12345u32);
    }

    #[test]
    fn keymut_alloc_get_mut() {
        let mut bag: Bag<u32, KeyMut<[u8]>> = KeyMut::alloc(10u32);
        {
            let val = bag.try_get_dirty_mut().ok().unwrap();
            *val = 20;
        }
        assert_eq!(*bag.try_get_dirty().ok().unwrap(), 20u32);
    }
}
