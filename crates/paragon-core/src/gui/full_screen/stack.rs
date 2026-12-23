use super::{CYCLE, Screen};

/// `DragonAgeGUISystem`'s full-screen stack and the shown bytes of its scenes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullScreenStack {
    /// The stack (+0x1E4), the last on top.
    ids: Vec<Screen>,
    /// The full-screen scenes shown (each scene's +0xBC): a scene pushed twice is shown once, and closed by the first
    /// pop.
    shown: Vec<Screen>,
    /// The last scene of the ring shown (+0x1D0).
    last_ring: Screen,
    /// The scenes closed whose movies are still to be told `FinishSceneFromGame`, in the order closed.
    closed: Vec<Screen>,
    /// Each scene shown (true: its `OnShow`, from `ShowScene` 0x0060AEB0) and closed (false: its `Close`, from
    /// `CloseScene` 0x00606650), in the order called, until the host's scene hooks take them: a scene closed and shown
    /// again before they look (`ShowOnlyFullScreen` 0x00611740 of the scene up) is both.
    changes: Vec<(Screen, bool)>,
    /// The GUI mode's screen (`GameModeGUI` +0x98, `SetScreen` 0x007183C0) asked outside the GUI mode: the last one
    /// asked, shown by the mode's enter (0x007187D0), after a conversation or a cutscene that holds the request.
    pub(super) waiting: Option<Screen>,
}

impl Default for FullScreenStack {
    /// The constructor's: an empty stack, and the inventory (8) as the ring's last (0x00613C99).
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            shown: Vec::new(),
            last_ring: Screen::Inventory,
            closed: Vec::new(),
            changes: Vec::new(),
            waiting: None,
        }
    }
}

impl FullScreenStack {
    /// Push `screen`, recording it as the ring's last entry when present in `cycle`.
    pub fn show_and_push_in(&mut self, screen: Screen, cycle: &[Screen]) {
        if screen == Screen::None {
            return;
        }
        if cycle.contains(&screen) {
            self.last_ring = screen;
        }
        self.show(screen);
        self.ids.push(screen);
    }

    /// `ShowAndPushScene` (0x00610CE0): kept as the ring's last when it is in [`CYCLE`], shown, and pushed. A scene
    /// shown already is pushed all the same (`ShowScene` 0x0060AEB0 refuses it, the push at 0x00610D13 does not).
    pub fn show_and_push(&mut self, screen: Screen) {
        self.show_and_push_in(screen, &CYCLE);
    }

    /// Pop every active full-screen scene, then show and push `screen` using `cycle`.
    pub fn show_only_in(&mut self, screen: Screen, cycle: &[Screen]) {
        self.pop_all();
        self.show_and_push_in(screen, cycle);
    }

    /// `ShowOnlyFullScreen` (0x00611740): every scene popped, then this one shown and pushed.
    pub fn show_only(&mut self, screen: Screen) {
        self.show_only_in(screen, &CYCLE);
    }

    /// `PopFullScreen` (0x0060F1E0): the top closed and taken off; nothing on an empty stack.
    pub fn pop(&mut self) {
        if let Some(top) = self.ids.last().copied() {
            self.close(top);
            self.ids.pop();
        }
    }

    /// `PopAllFullScreens` (0x0060F240): popped until empty, the top first.
    pub fn pop_all(&mut self) {
        while !self.ids.is_empty() {
            self.pop();
        }
    }

    /// `HideAndUnstack` (0x0060FAC0): the scene closed, then every one of its ids taken off the stack, the others
    /// keeping their order.
    pub fn hide_and_unstack(&mut self, screen: Screen) {
        self.close(screen);
        self.ids.retain(|s| *s != screen);
    }

    /// Every id of the scene taken off with no close (`VectorRemoveValue` on +0x1E4, as `DialogBoxClosedMessage`
    /// 0x0060FB50 takes the popup layer off): the scene stays shown.
    pub fn remove(&mut self, screen: Screen) {
        self.ids.retain(|s| *s != screen);
    }

    /// The scene on top; none for an empty stack.
    pub fn top(&self) -> Screen {
        self.ids.last().copied().unwrap_or_default()
    }

    /// The scene at the stack's bottom, the one the others were pushed over; none for an empty stack.
    pub fn base(&self) -> Screen {
        self.ids.first().copied().unwrap_or_default()
    }

    /// The ids on the stack, the bottom first.
    pub fn ids(&self) -> &[Screen] {
        &self.ids
    }

    /// Whether the stack holds no id.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether the scene is shown (its +0xBC).
    pub(super) fn is_up(&self, screen: Screen) -> bool {
        self.shown.contains(&screen)
    }

    /// The last scene of the ring shown, which `DisplayLastFullScreenGUIMessage` shows again.
    pub fn last_ring(&self) -> Screen {
        self.last_ring
    }

    /// The scene cycled from a single-element stack within `cycle`.
    pub fn cycled_in(&self, cycle: &[Screen], right: bool) -> Option<Screen> {
        match self.ids.as_slice() {
            [only] => only.cycled_in(cycle, right),
            _ => None,
        }
    }

    /// The scene Tab or Shift+Tab shows: only with exactly one id on the stack and that id in the ring
    /// (`CycleFullScreenGUILeft` 0x006117B0, `Right` 0x00611890: the stack's count tested at 0x006117CC).
    pub fn cycled(&self, right: bool) -> Option<Screen> {
        self.cycled_in(&CYCLE, right)
    }

    /// The scenes closed since the host last took them: each movie is to be told `_root.FinishSceneFromGame()`, then
    /// dropped unless its scene is shown again.
    pub fn take_closed(&mut self) -> Vec<Screen> {
        std::mem::take(&mut self.closed)
    }

    /// The scenes shown (true) and closed (false) since the host last took them, in the order called.
    pub fn take_changes(&mut self) -> Vec<(Screen, bool)> {
        std::mem::take(&mut self.changes)
    }

    /// The screen asked for outside the GUI mode, taken to be shown by its enter.
    pub fn take_waiting(&mut self) -> Option<Screen> {
        self.waiting.take()
    }

    /// The scenes closed and not yet taken.
    pub fn closed(&self) -> &[Screen] {
        &self.closed
    }

    /// Part of `GUI::DragonAgeGUISystem::ShowScene` (0x0060AEB0). Record the OnShow transition for the host.
    /// [`crate::gui::system::gui_opened`] handles script delivery for all scenes. The stack is not touched: a
    /// scene shown so alone (the party picker's cover, 0x22, `GameModePartyPicker::Enter` 0x0076CF40) is up but on no
    /// stack, so it asks for no GUI mode ([`super::Tree::follow_gui_mode`]).
    pub fn show(&mut self, screen: Screen) {
        if screen != Screen::None && !self.shown.contains(&screen) {
            self.shown.push(screen);
            self.changes.push((screen, true));
        }
    }

    /// `CloseScene` (0x00606650): a scene shown is closed (its `Close`, 0x00A55910: shown cleared, its movie finished);
    /// one not shown is left. The stack is not touched.
    pub fn close(&mut self, screen: Screen) {
        if let Some(at) = self.shown.iter().position(|s| *s == screen) {
            self.shown.remove(at);
            self.closed.push(screen);
            self.changes.push((screen, false));
        }
    }
}

#[cfg(test)]
mod changes_tests {
    use super::*;

    /// `ShowScene` (0x0060AEB0) runs a scene's `OnShow` only for a scene not shown, and `CloseScene` (0x00606650) its
    /// `Close` only for one shown; `ShowOnlyFullScreen` (0x00611740) of the scene up closes it and shows it again, both
    /// told in that order.
    #[test]
    fn each_show_and_close_is_told_in_order_a_reopen_of_the_scene_up_included() {
        let mut s = FullScreenStack::default();
        s.show(Screen::None);
        s.show_and_push(Screen::Options);
        s.show(Screen::Options);
        assert_eq!(
            s.take_changes(),
            [(Screen::Options, true)],
            "a scene shown already is not shown again"
        );
        s.show_only(Screen::Options);
        assert_eq!(s.take_changes(), [(Screen::Options, false), (Screen::Options, true)]);
        s.show_only(Screen::Journal);
        s.close(Screen::Options);
        assert_eq!(
            s.take_changes(),
            [(Screen::Options, false), (Screen::Journal, true)],
            "a scene closed already is not closed again"
        );
    }
}
