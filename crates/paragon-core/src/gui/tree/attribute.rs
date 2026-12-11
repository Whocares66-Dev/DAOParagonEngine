//! A value of the data tree that tells its observers when it changes: `SmartData::Attribute` (its interface
//! `IAttribute`, 0x00ADDCFC), whose `Set` (slot 21: 0x007358C0 for `Attribute<bool>`, 0x00413550 for a member map)
//! stores the value and tells its observers only when the value differs, and whose `NotifyObservers` (slot 9,
//! 0x006EB1D0 into `Messages::Observable::NotifyObservers` 0x004C4F30) tells them whatever it holds, as a list's owner
//! does when it builds the list again (`AbilityChains::Find` 0x0062E9C0 at 0x0062EA45).
//!
//! Here an attribute counts the times it has told ([`Notices`]): an observer remembers the count it last saw on each
//! attribute of its path, and a count that moved on is the notice it was sent (observer.rs). Nothing is queued in the
//! attribute, as nothing is in the exe's.

/// How many times an attribute has told its observers. Only its change means anything: two counts are compared, never
/// read as a number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notices(u32);

impl Notices {
    /// The count after one more notice.
    pub(crate) fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    pub(crate) fn count(self) -> u32 {
        self.0
    }
}

/// A value and the notices it has sent.
#[derive(Clone, Debug, Default)]
pub struct Attribute<T> {
    value: T,
    notices: Notices,
}

impl<T: PartialEq> Attribute<T> {
    /// An attribute holding `value`, which has told no one yet.
    pub fn new(value: T) -> Self {
        Self {
            value,
            notices: Notices::default(),
        }
    }

    /// The value held.
    pub fn get(&self) -> &T {
        &self.value
    }

    /// `Set` (slot 21, 0x007358C0): the value stored, and the observers told only when it differs from the one held.
    pub fn set(&mut self, value: T) {
        if self.value != value {
            self.value = value;
            self.notify();
        }
    }

    /// `NotifyObservers` (slot 9, 0x006EB1D0): every observer told, whatever the value.
    pub fn notify(&mut self) {
        self.notices = self.notices.next();
    }

    /// The notices sent so far, for an observer to compare with the count it saw.
    pub fn notices(&self) -> Notices {
        self.notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Set` 0x007358C0: the same value again tells no one; a different one tells once, and is held.
    #[test]
    fn a_set_tells_only_a_different_value() {
        let mut a = Attribute::new(3);
        let before = a.notices();
        a.set(3);
        assert_eq!(a.notices(), before, "the same value tells no one");
        a.set(4);
        assert_ne!(a.notices(), before);
        assert_eq!(*a.get(), 4);
    }

    /// `NotifyObservers` 0x006EB1D0: a notice whatever the value, as a list built again sends.
    #[test]
    fn a_notify_tells_whatever_the_value() {
        let mut a = Attribute::new(vec![1, 2]);
        let before = a.notices();
        a.notify();
        assert_ne!(a.notices(), before);
        assert_eq!(*a.get(), [1, 2]);
    }
}
