use super::*;

impl<Q, T: Save<Q>, const N: usize> Save<Q> for [T; N]
where T::DstBlob: Copy + Default
{
    type DstBlob = [T::DstBlob; N];
    type SavePoll = ArraySavePoll<T::SavePoll, N>;

    fn init_save(&self) -> Self::SavePoll {
        ArraySavePoll {
            idx: 0,
            polls: std::array::from_fn(|i| self[i].init_save()),
        }
    }
}

/// In progress save operation for a fixed size array.
pub struct ArraySavePoll<T, const N: usize> {
    idx: usize,
    polls: [T; N],
}

impl<T: SavePoll, const N: usize> SavePoll for ArraySavePoll<T, N>
where T::DstBlob: Copy + Default
{
    type SrcPtr = T::SrcPtr;
    type DstPtr = T::DstPtr;
    type DstBlob = [T::DstBlob; N];

    fn save_poll<S>(&mut self, saver: &mut S) -> Result<(), S::Error>
        where S: Saver<SrcPtr = Self::SrcPtr, DstPtr = Self::DstPtr>
    {
        while self.idx < N {
            self.polls[self.idx].save_poll(saver)?;
            self.idx += 1;
        }
        Ok(())
    }

    fn encode_blob(&self) -> Self::DstBlob {
        let mut result = [T::DstBlob::default(); N];
        for i in 0..N {
            result[i] = self.polls[i].encode_blob();
        }
        result
    }
}
