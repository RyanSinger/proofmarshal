// Scalar Load implementations are provided by the blanket `impl<T: Primitive> Load for T`
// in the `primitive` module. This module contains tests verifying those implementations.

#[cfg(test)]
mod tests {
    use crate::load::Load;
    use crate::validate::MaybeValid;

    #[test]
    fn load_bool_true() {
        let result: bool = <bool as Load>::load(&true, &());
        assert!(result);
    }

    #[test]
    fn load_bool_false() {
        let result: bool = <bool as Load>::load(&false, &());
        assert!(!result);
    }

    #[test]
    fn load_u8() {
        let result: u8 = <u8 as Load>::load(&42u8, &());
        assert_eq!(result, 42);
    }

    #[test]
    fn load_u16() {
        let result: u16 = <u16 as Load>::load(&1234u16, &());
        assert_eq!(result, 1234);
    }

    #[test]
    fn load_u32() {
        let result: u32 = <u32 as Load>::load(&0xDEAD_BEEFu32, &());
        assert_eq!(result, 0xDEAD_BEEF);
    }

    #[test]
    fn load_u64() {
        let result: u64 = <u64 as Load>::load(&999_999u64, &());
        assert_eq!(result, 999_999);
    }

    #[test]
    fn load_maybe_valid_u32() {
        let blob: u32 = 42;
        let mv: MaybeValid<u32> = <u32 as Load>::load_maybe_valid(MaybeValid::new(&blob), &());
        assert_eq!(mv.trust(), 42);
    }
}
