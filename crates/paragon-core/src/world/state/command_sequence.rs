//! `CommandPool::New`'s sequence number. To go to `game/commands/`.

use crate::world::World;
use crate::world::resources::CommandSequence;

impl CommandSequence {
    /// A new command's own id, its sequence number (`Command::SetSequence` 0x00742080, the command's word +0):
    /// `CommandPool::New` (0x007468C0). The handler's word (+0x48) is the next number to give. A non-zero one is
    /// given and the word goes up by one, wrapping past 65535 to 0 (`ADD EAX, 0x1` and the word store at 0x007468D9).
    /// A word of 0 (`JBE` at 0x007468D4) is set to 1 and 1 is given (0x007468EA), so the word stays 1 and the next
    /// command gets 1 again. A command never gets 0, the null command's.
    pub fn next_id(&mut self) -> u64 {
        let sequence = self.0;
        if sequence != 0 {
            self.0 = sequence.wrapping_add(1);
            u64::from(sequence)
        } else {
            self.0 = 1;
            1
        }
    }
}

impl World {
    pub(crate) fn next_command_id(&mut self) -> u64 {
        self.command_sequence_mut().next_id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CSCommandHandler (0x00746840) starts at 1. NewCommand (0x007468C0) increments a nonzero word,
    /// but after wrapping to zero it returns 1 and leaves 1 for the next command too.
    #[test]
    fn command_ids_start_at_one_and_skip_zero_on_wrap() {
        for (start, expected) in [
            (None, &[(1, 2), (2, 3)][..]),
            (Some(40), &[(40, 41), (41, 42)]),
            (Some(u16::MAX), &[(65535, 0), (1, 1), (1, 2), (2, 3)]),
        ] {
            let mut w = World::default();
            if let Some(start) = start {
                w.command_sequence_mut().0 = start;
            }
            for &(id, next) in expected {
                assert_eq!(w.next_command_id(), id, "start {start:?}");
                assert_eq!(w.command_sequence().0, next, "after {id}");
            }
        }
    }
}
