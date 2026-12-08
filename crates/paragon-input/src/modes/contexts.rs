use super::{InputModes, Slot};

impl InputModes {
    /// `PushContext` (0x005205A0): the name onto the interface's stack, whether a group has it or not, and its group,
    /// if one has it now, into the slot (`Activate` 0x00890CA0 by name).
    pub fn push_context(&mut self, name: &str) {
        self.contexts.push(name.into());
        if let Some(group) = self.named(name) {
            self.activate(Slot::Interface, group);
        }
    }

    /// `PopContext` (0x0051FA40): the stack cut at the name's first place from the bottom (0x0051F550), it and all
    /// above it gone (0x0051F910), and the name now on top put in the slot (`Activate` 0x00890CA0), or, the stack
    /// empty, the popped name taken from it (`Deactivate` 0x00890DB0). One stack for the whole interface, by name: a
    /// movie's pushes above its own context go with it. Both are by name, the group looked up at the pop: a name no
    /// group has changes no slot, though it is on the stack and its pop cuts it.
    pub fn pop_context(&mut self, name: &str) {
        let Some(at) = self.contexts.iter().position(|n| &**n == name) else {
            return;
        };
        self.contexts.truncate(at);
        match self.contexts.last() {
            Some(top) => {
                if let Some(group) = self.named(top) {
                    self.activate(Slot::Interface, group);
                }
            }
            None => {
                if let Some(group) = self.named(name) {
                    self.deactivate(Slot::Interface, group);
                }
            }
        }
    }
}
