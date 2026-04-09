use super::*;

impl<T: Load, const N: usize> Load for [T; N] {
    type Blob = [T::Blob; N];
    type PtrClean = T::PtrClean;
    type Zone = T::Zone;

    fn load_maybe_valid(blob: MaybeValid<&Self::Blob>, zone: &Self::Zone) -> MaybeValid<Self> {
        let blob = blob.trust();
        let arr: [T; N] = std::array::from_fn(|i| T::load(&blob[i], zone));
        arr.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_array_of_u32() {
        let blob: [u32; 3] = [10, 20, 30];
        let loaded: [u32; 3] = <[u32; 3] as Load>::load(&blob, &());
        assert_eq!(loaded, [10, 20, 30]);
    }
}
