//! External movie dragging and drag data defaults.

/// The interface's external drag (`StartDraggingMessage` 0x0060F3D0, `StopDraggingMessage` 0x0060F5E0): the GUI's
/// dragging attribute (`GUI.Dragging`, +0x194, which turns the cursor to hand2), the front movie recorded when it began
/// (+0x234), and the work the host does in the movies: the Tooltips movie told to follow the pointer
/// (`Tooltips.StartDragging`, and joined to the manager's drag list, 0x005159A0, which sends it the pointer's moves and
/// releases) and the recorded movie told it has ended (`Behaviour.DragAndDropable.StopExternalDrag`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExternalDrag {
    /// `GUI.Dragging`.
    pub active: bool,
    /// The `StartDraggingMessage`'s two floats (its +4 and +8), which `HandleMessage_StartDraggingMessage` 0x0060F3D0
    /// widens to doubles (0x0060F53E-0x0060F554) and hands to `Tooltips.StartDragging` as its two arguments.
    pub at: (f32, f32),
    /// The movie in front when the drag began; none when no movie was up.
    pub from: Option<String>,
    /// Asked to begin or to end: the host settles them where it has the movies (`settle`).
    pub beginning: bool,
    pub ending: bool,
    /// Tooltips is to be given [`handle_message_start_dragging_message`]'s calls, with [`ExternalDrag::at`].
    pub tell_tooltips: bool,
    /// The movie to tell `StopExternalDrag`, if the exe tells one.
    pub end: Option<String>,
    /// The `StopDraggingMessage`'s bool (its +4), the one value `StopExternalDrag` is called with (a GFx bool,
    /// 0x0060F648-0x0060F669).
    pub end_value: bool,
}

impl ExternalDrag {
    /// `StartDragging` (`HandleMessage_StartDraggingMessage` 0x0060F3D0): the attribute set (+0x194's slot 0x54 with 1,
    /// 0x0060F40F), the message's two floats kept for `Tooltips.StartDragging`, and the host asked to begin.
    pub fn start(&mut self, at: (f32, f32)) {
        self.active = true;
        self.at = at;
        self.beginning = true;
        self.ending = false;
    }

    /// `StopDragging` (`HandleMessage_StopDraggingMessage` 0x0060F5E0): the attribute cleared and the host asked to
    /// end, the message's bool kept for the call it makes.
    pub fn stop(&mut self, value: bool) {
        self.active = false;
        self.end_value = value;
        self.ending = true;
        self.beginning = false;
    }

    /// The host's turn, with the movie in front now (the last under the pointer). A begin records it and has Tooltips
    /// told; an end tells the front movie if there is one, else the one recorded (0x0060F5E0 tests both, and tells
    /// nothing when neither exists), and clears the record.
    pub fn settle(&mut self, front: Option<String>) {
        if self.beginning {
            self.beginning = false;
            self.from = front;
            self.tell_tooltips = true;
        } else if self.ending {
            self.ending = false;
            self.end = front.or(self.from.take());
        }
    }
}

/// The button of the press `HandleMessage_StartDraggingMessage` 0x0060F3D0 sends Tooltips: the event's button field,
/// zeroed at 0x0060F4C5, which is the left button.
pub const START_DRAGGING_BUTTON: u8 = 0;

/// A call `HandleMessage_StartDraggingMessage` 0x0060F3D0 makes on the Tooltips movie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StartDraggingCall {
    /// A press of this button at the pointer, sent to the movie's view itself (event type 2, 0x0060F4B9, through the
    /// view's slot 0x98 at 0x0060F4F6) and not through `GuiMovie::MouseDown`, so the movie's held mask is not touched.
    Press(u8),
    /// A mouse move to the pointer (`GuiMovie::SendMouseMove` 0x00518860 with the inside flag 1, 0x0060F51E).
    Move,
    /// The movie stepped by this time (`MovieRecord::Step(0, 0, 0)`, 0x0060F532).
    Step(f32),
    /// `Tooltips.StartDragging` invoked with these two numbers (0x0060F56E).
    Invoke([f64; 2]),
}

/// `GUI::DragonAgeGUISystem::HandleMessage_StartDraggingMessage` 0x0060F3D0, what it does to the Tooltips movie when
/// `FindMovie` answers one (0x0060F478), in its order: a left press at the pointer, a move to the same point, a
/// zero-time step, then `Tooltips.StartDragging` with the message's two floats (`at`, its +4 and +8) widened to doubles
/// (0x0060F53E-0x0060F554). The attribute and the record of the front movie are [`ExternalDrag::start`] and
/// [`ExternalDrag::settle`].
///
/// Left: the pointer is input 0x2B's raw pair (`Input::AxisPair`, 0x0060F499), where the host has it mapped into the
/// interface's viewport; the wide strings, the view's reference released (0x0060F513), the cookie and the SEH frame are
/// plumbing; `ScaleformManager::StartDragging` (0x0060F5A3) is the host's, where the movies are, and does nothing for a
/// Tooltips that is not loaded (the null test at 0x005159A3).
pub fn handle_message_start_dragging_message(at: (f32, f32)) -> [StartDraggingCall; 4] {
    [
        StartDraggingCall::Press(START_DRAGGING_BUTTON),
        StartDraggingCall::Move,
        StartDraggingCall::Step(0.0),
        StartDraggingCall::Invoke([f64::from(at.0), f64::from(at.1)]),
    ]
}

/// `GUI.DragData`'s fields as the constructor leaves them (`DragData::DragData` 0x0060DD80, which names each attribute
/// by the CRC of its name): the eight strings empty, the rest 0 or false. The movies fill them for the drag they begin;
/// this is what a field holds before that. None for a name the object has no attribute under.
pub fn drag_data_default(field: &str) -> Option<&'static str> {
    DRAG_DATA_DEFAULTS
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, default)| *default)
}

const DRAG_DATA_DEFAULTS: [(&str, &str); 17] = [
    ("DragImage", ""),
    ("ItemTag", ""),
    ("RefTemplate", ""),
    ("DragSource", ""),
    ("OnPickupCallback", ""),
    ("OnValidDropCallback", ""),
    ("OnInvalidDropCallback", ""),
    ("DragAbortAttribute", ""),
    ("AbilityID", "0"),
    ("ObjectID", "0"),
    ("StackSize", "0"),
    ("InfiniteStock", "0"),
    ("OwnedByStore", "0"),
    ("OwnedByBook", "0"),
    ("OwnedByInventory", "0"),
    ("OwnedByQuickbar", "0"),
    ("Indestructible", "0"),
];

/// Typed storage for `GUI.DragData.*` (`DragData::DragData` 0x0060DD80).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragData {
    values: [String; DRAG_DATA_DEFAULTS.len()],
}

impl Default for DragData {
    fn default() -> Self {
        Self {
            values: DRAG_DATA_DEFAULTS.map(|(_, default)| default.to_owned()),
        }
    }
}

impl DragData {
    pub fn get(&self, field: &str) -> Option<String> {
        let idx = DRAG_DATA_DEFAULTS.iter().position(|(name, _)| *name == field)?;
        Some(self.values[idx].clone())
    }

    pub fn set(&mut self, field: &str, value: &str) -> bool {
        let Some(idx) = DRAG_DATA_DEFAULTS.iter().position(|(name, _)| *name == field) else {
            return false;
        };
        value.clone_into(&mut self.values[idx]);
        true
    }
}
