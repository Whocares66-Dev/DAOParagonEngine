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

    /// `CommandPool::New` (0x007468C0): a command gets the counter, and the counter goes up by one (0x007468D6 to
    /// 0x007468E1).
    #[test]
    fn command_pool_new_0x007468c0_gives_the_counter_and_raises_it() {
        let mut w = World::default();
        w.command_sequence_mut().0 = 40;
        assert_eq!([w.next_command_id(), w.next_command_id()], [40, 41]);
        assert_eq!(w.command_sequence().0, 42);
    }

    /// `CSCommandHandler::CSCommandHandler` (0x00746840) starts the counter at 1 (0x0074689C), so a world's first
    /// command is 1 and its second 2 (`CommandPool::New` 0x007468C0).
    #[test]
    fn command_pool_new_0x007468c0_numbers_a_new_worlds_commands_from_1() {
        let mut w = World::default();
        assert_eq!([w.next_command_id(), w.next_command_id()], [1, 2]);
    }

    /// `CommandPool::New` (0x007468C0): the counter is a word, so giving 65535 leaves it at 0 (the 16-bit store at
    /// 0x007468DD).
    #[test]
    fn command_pool_new_0x007468c0_wraps_the_word_past_65535_to_0() {
        let mut w = World::default();
        w.command_sequence_mut().0 = u16::MAX;
        assert_eq!(w.next_command_id(), u64::from(u16::MAX));
        assert_eq!(w.command_sequence().0, 0);
    }

    /// `CommandPool::New` (0x007468C0): a counter of 0 (`JBE` at 0x007468D4) is set to 1 and 1 is given (0x007468EA).
    /// The counter stays 1, so after a wrap 1 is given twice, and never 0.
    #[test]
    fn command_pool_new_0x007468c0_gives_1_twice_after_a_wrap() {
        let mut w = World::default();
        w.command_sequence_mut().0 = u16::MAX;
        let given: Vec<u64> = (0..4).map(|_| w.next_command_id()).collect();
        assert_eq!(given, [u64::from(u16::MAX), 1, 1, 2]);
        assert!(!given.contains(&0));
    }
}
