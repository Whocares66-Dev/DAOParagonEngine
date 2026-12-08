use crate::tables::{NumberedInput, Rule};
use std::borrow::Cow;
use std::collections::HashSet;

pub(super) enum Decision {
    Bar,
    Allow,
    Unspecified,
}

impl Decision {
    fn from_rule(explicit_bar: bool, bar_other: bool, allows: impl FnOnce() -> bool) -> Self {
        if explicit_bar {
            Self::Bar
        } else if allows() {
            Self::Allow
        } else if bar_other {
            Self::Bar
        } else {
            Self::Unspecified
        }
    }
}

/// One group's rules.
#[derive(Debug, Default)]
pub(super) struct Rules {
    allowed_inputs: HashSet<NumberedInput>,
    barred_inputs: HashSet<NumberedInput>,
    allowed_texts: HashSet<Cow<'static, str>>,
    barred_texts: HashSet<Cow<'static, str>>,
    /// Byte +1: every input not allowed is barred.
    bar_other_inputs: bool,
    /// Byte +0: every text not allowed is barred (`BlockGameMessagesByDefault` 0x0051C390 sets it too).
    bar_other_texts: bool,
    /// Byte +0x2C: every text is allowed (0x0088E690).
    allow_all_texts: bool,
}

impl Rules {
    pub(super) fn register(&mut self, rule: Rule) {
        match rule {
            Rule::AllowText(text) => _ = self.allowed_texts.insert(Cow::Borrowed(text)),
            Rule::BarText(text) => _ = self.barred_texts.insert(Cow::Borrowed(text)),
            Rule::AllowInput(input) => _ = self.allowed_inputs.insert(input),
            Rule::BarInput(input) => _ = self.barred_inputs.insert(input),
            Rule::BarOtherTexts => self.block_other_texts(),
            Rule::BarOtherInputs => self.bar_other_inputs = true,
            Rule::AllowAllTexts => self.allow_all_texts = true,
        }
    }

    pub(super) fn allow_text(&mut self, text: &str) {
        if !self.allowed_texts.contains(text) {
            self.allowed_texts.insert(Cow::Owned(text.to_owned()));
        }
    }

    pub(super) fn bar_text(&mut self, text: &str) {
        if !self.barred_texts.contains(text) {
            self.barred_texts.insert(Cow::Owned(text.to_owned()));
        }
    }

    pub(super) fn block_other_texts(&mut self) {
        self.bar_other_texts = true;
    }

    /// `InputModeGroup::AllowsInput` (0x0088EC00) and `BarsInput` (0x0088EC40).
    pub(super) fn input(&self, input: NumberedInput) -> Decision {
        Decision::from_rule(self.barred_inputs.contains(&input), self.bar_other_inputs, || {
            self.allowed_inputs.contains(&input)
        })
    }

    /// `AllowsText` (0x0088F1D0) and `BarsText` (0x0088F220).
    pub(super) fn text(&self, text: &str) -> Decision {
        Decision::from_rule(self.barred_texts.contains(text), self.bar_other_texts, || {
            self.allow_all_texts || self.allowed_texts.contains(text)
        })
    }
}
