//! Controllers through SDL 3 (`native/sdl3.cmake`), the same on Windows, macOS and Linux. SDL finds them, knows each
//! model's layout and reports buttons by where they are on the pad; this declares the few of its functions that takes.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int};
use std::marker::PhantomData;
use std::ptr::NonNull;

use crate::{Error, Result};

#[repr(C)]
struct RawPad {
    _private: [u8; 0],
}

/// `SDL_GamepadDeviceEvent`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawDeviceEvent {
    kind: u32,
    reserved: u32,
    timestamp: u64,
    which: u32,
}

/// `SDL_GamepadButtonEvent`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawButtonEvent {
    kind: u32,
    reserved: u32,
    timestamp: u64,
    which: u32,
    button: u8,
    down: u8,
}

/// `SDL_GamepadAxisEvent`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawAxisEvent {
    kind: u32,
    reserved: u32,
    timestamp: u64,
    which: u32,
    axis: u8,
    padding: [u8; 3],
    value: i16,
}

/// `SDL_Event`: 128 bytes, every member of the union starting with the event's type.
#[repr(C)]
union RawEvent {
    kind: u32,
    device: RawDeviceEvent,
    button: RawButtonEvent,
    axis: RawAxisEvent,
    size: [u64; 16],
}

const SDL_INIT_GAMEPAD: u32 = 0x2000;
const SDL_EVENT_GAMEPAD_AXIS_MOTION: u32 = 0x650;
const SDL_EVENT_GAMEPAD_BUTTON_DOWN: u32 = 0x651;
const SDL_EVENT_GAMEPAD_BUTTON_UP: u32 = 0x652;
const SDL_EVENT_GAMEPAD_ADDED: u32 = 0x653;
const SDL_EVENT_GAMEPAD_REMOVED: u32 = 0x654;

unsafe extern "C" {
    fn SDL_SetMainReady();
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> bool;
    fn SDL_InitSubSystem(flags: u32) -> bool;
    fn SDL_QuitSubSystem(flags: u32);
    fn SDL_GetError() -> *const c_char;
    fn SDL_PollEvent(event: *mut RawEvent) -> bool;
    fn SDL_OpenGamepad(id: u32) -> *mut RawPad;
    fn SDL_CloseGamepad(pad: *mut RawPad);
    fn SDL_GetGamepadName(pad: *mut RawPad) -> *const c_char;
    fn SDL_GetGamepadType(pad: *mut RawPad) -> c_int;
    fn SDL_GetGamepadVendor(pad: *mut RawPad) -> u16;
    fn SDL_GetGamepadProduct(pad: *mut RawPad) -> u16;
    fn SDL_GetGamepadButton(pad: *mut RawPad, button: c_int) -> bool;
    fn SDL_GetGamepadAxis(pad: *mut RawPad, axis: c_int) -> i16;
}

/// A button by its place on the pad: `West` is X on an Xbox pad and Square on a PlayStation one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    South,
    East,
    West,
    North,
    Back,
    Guide,
    Start,
    LeftStick,
    RightStick,
    LeftShoulder,
    RightShoulder,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

impl Button {
    /// In the order of `SDL_GamepadButton`. What follows there (paddles, the touchpad's click) has no use in the game.
    const ALL: [Self; 15] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::Back,
        Self::Guide,
        Self::Start,
        Self::LeftStick,
        Self::RightStick,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::DPadUp,
        Self::DPadDown,
        Self::DPadLeft,
        Self::DPadRight,
    ];
}

/// A stick's direction in `-1.0..=1.0`, right and up positive, or a trigger's pull in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

impl Axis {
    /// In the order of `SDL_GamepadAxis`.
    const ALL: [Self; 6] = [
        Self::LeftX,
        Self::LeftY,
        Self::RightX,
        Self::RightY,
        Self::LeftTrigger,
        Self::RightTrigger,
    ];

    /// SDL's value (`-32768..=32767`, down positive; a trigger's from 0) as the axis has it.
    fn scaled(self, raw: i16) -> f32 {
        let value = (f32::from(raw) / f32::from(i16::MAX)).max(-1.0);
        match self {
            Self::LeftY | Self::RightY => -value,
            _ => value,
        }
    }
}

/// Whose symbols are printed on the buttons, where SDL knows the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Xbox,
    PlayStation,
}

impl Family {
    /// From `SDL_GamepadType`.
    fn from_type(kind: c_int) -> Option<Self> {
        match kind {
            // SDL_GAMEPAD_TYPE_XBOX360, XBOXONE.
            2 | 3 => Some(Self::Xbox),
            // SDL_GAMEPAD_TYPE_PS3, PS4, PS5.
            4..=6 => Some(Self::PlayStation),
            _ => None,
        }
    }
}

/// What a controller is, told when it connects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadInfo {
    pub name: String,
    pub family: Option<Family>,
    pub vendor: Option<u16>,
    pub product: Option<u16>,
}

/// A change on one controller.
#[derive(Clone, Debug, PartialEq)]
pub struct GamepadEvent {
    /// SDL's number for the controller, not used again after it goes.
    pub pad: u32,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Connected(PadInfo),
    Disconnected,
    /// A button went down (`true`) or up.
    Button(Button, bool),
    /// A stick or trigger moved to the value.
    Axis(Axis, f32),
}

/// SDL's gamepad subsystem and the controllers open in it. SDL keeps its state for the whole process and wants one
/// thread for all of this, so there is one of these and it stays on the thread that made it.
#[derive(Debug)]
pub struct Gamepads {
    open: HashMap<u32, NonNull<RawPad>>,
    not_send: PhantomData<*mut ()>,
}

impl Gamepads {
    /// Starts SDL; the controllers already plugged in are the first [`Self::poll`]'s events.
    pub fn new() -> Result<Self> {
        // SAFETY: plain calls with constant strings, before SDL is started.
        let started = unsafe {
            SDL_SetMainReady();
            // Ctrl+C stays the process's own.
            SDL_SetHint(c"SDL_NO_SIGNAL_HANDLERS".as_ptr(), c"1".as_ptr());
            // SDL has no window whose focus it could go by; the caller drops input while the game's is not focused.
            SDL_SetHint(c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(), c"1".as_ptr());
            SDL_InitSubSystem(SDL_INIT_GAMEPAD)
        };
        if !started {
            return Err(last_error());
        }
        Ok(Self {
            open: HashMap::new(),
            not_send: PhantomData,
        })
    }

    /// Appends what has happened since the last call to `out`, oldest first.
    pub fn poll(&mut self, out: &mut Vec<GamepadEvent>) {
        let mut event = RawEvent { size: [0; 16] };
        // SAFETY: SDL is started and this is its thread; `event` has the size and alignment of `SDL_Event`.
        while unsafe { SDL_PollEvent(&raw mut event) } {
            // SAFETY: every event starts with its type, and each member is read only for the types that have it.
            let (pad, change) = unsafe {
                match event.kind {
                    SDL_EVENT_GAMEPAD_ADDED => {
                        self.connect(event.device.which, out);
                        continue;
                    }
                    SDL_EVENT_GAMEPAD_REMOVED => {
                        self.disconnect(event.device.which, out);
                        continue;
                    }
                    SDL_EVENT_GAMEPAD_BUTTON_DOWN | SDL_EVENT_GAMEPAD_BUTTON_UP => {
                        let raw = event.button;
                        let button = Button::ALL.get(usize::from(raw.button));
                        (raw.which, button.map(|&button| Change::Button(button, raw.down != 0)))
                    }
                    SDL_EVENT_GAMEPAD_AXIS_MOTION => {
                        let raw = event.axis;
                        let axis = Axis::ALL.get(usize::from(raw.axis));
                        (raw.which, axis.map(|&axis| Change::Axis(axis, axis.scaled(raw.value))))
                    }
                    _ => continue,
                }
            };
            if let Some(change) = change
                && self.open.contains_key(&pad)
            {
                out.push(GamepadEvent { pad, change });
            }
        }
    }

    fn connect(&mut self, pad: u32, out: &mut Vec<GamepadEvent>) {
        if self.open.contains_key(&pad) {
            return;
        }
        // SAFETY: SDL is started; a controller that has gone again gives null.
        let Some(raw) = NonNull::new(unsafe { SDL_OpenGamepad(pad) }) else {
            return;
        };
        self.open.insert(pad, raw);
        let raw = raw.as_ptr();
        let mut push = |change| out.push(GamepadEvent { pad, change });
        let nonzero = |id: u16| (id != 0).then_some(id);
        // SAFETY: `raw` is open.
        let info = unsafe {
            PadInfo {
                name: string(SDL_GetGamepadName(raw)).unwrap_or_else(|| "Game Controller".to_owned()),
                family: Family::from_type(SDL_GetGamepadType(raw)),
                vendor: nonzero(SDL_GetGamepadVendor(raw)),
                product: nonzero(SDL_GetGamepadProduct(raw)),
            }
        };
        push(Change::Connected(info));
        // SDL reports changes only: what is held or tilted as the controller connects is asked for.
        for (index, &button) in (0..).zip(&Button::ALL) {
            // SAFETY: `raw` is open.
            if unsafe { SDL_GetGamepadButton(raw, index) } {
                push(Change::Button(button, true));
            }
        }
        for (index, &axis) in (0..).zip(&Axis::ALL) {
            // SAFETY: `raw` is open.
            let value = unsafe { SDL_GetGamepadAxis(raw, index) };
            if value != 0 {
                push(Change::Axis(axis, axis.scaled(value)));
            }
        }
    }

    fn disconnect(&mut self, pad: u32, out: &mut Vec<GamepadEvent>) {
        if let Some(raw) = self.open.remove(&pad) {
            // SAFETY: `raw` was open, and is not kept.
            unsafe { SDL_CloseGamepad(raw.as_ptr()) };
            let change = Change::Disconnected;
            out.push(GamepadEvent { pad, change });
        }
    }
}

impl Drop for Gamepads {
    fn drop(&mut self) {
        for (_, raw) in self.open.drain() {
            // SAFETY: `raw` was open, and is not kept.
            unsafe { SDL_CloseGamepad(raw.as_ptr()) };
        }
        // SAFETY: undoes the `SDL_InitSubSystem` of `new`.
        unsafe { SDL_QuitSubSystem(SDL_INIT_GAMEPAD) };
    }
}

fn last_error() -> Error {
    // SAFETY: SDL gives a string, empty without an error.
    Error(unsafe { string(SDL_GetError()) }.unwrap_or_else(|| "SDL gave no reason".to_owned()))
}

/// # Safety
/// `text` is null or a C string.
unsafe fn string(text: *const c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: as the caller says.
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    (!text.is_empty()).then(|| text.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{offset_of, size_of};

    /// `SDL_VirtualJoystickDesc`: a controller the test plays.
    #[repr(C)]
    struct RawVirtual {
        version: u32,
        kind: u16,
        padding: u16,
        vendor: u16,
        product: u16,
        axes: u16,
        buttons: u16,
        balls: u16,
        hats: u16,
        touchpads: u16,
        sensors: u16,
        padding2: [u16; 2],
        button_mask: u32,
        axis_mask: u32,
        name: *const c_char,
        /// The touchpads, the sensors, the user's data and the eight callbacks: none.
        rest: [*const c_void; 11],
    }

    unsafe extern "C" {
        fn SDL_AttachVirtualJoystick(desc: *const RawVirtual) -> u32;
        fn SDL_DetachVirtualJoystick(id: u32) -> bool;
        fn SDL_OpenJoystick(id: u32) -> *mut c_void;
        fn SDL_CloseJoystick(joystick: *mut c_void);
        fn SDL_SetJoystickVirtualAxis(joystick: *mut c_void, axis: c_int, value: i16) -> bool;
        fn SDL_SetJoystickVirtualButton(joystick: *mut c_void, button: c_int, down: bool) -> bool;
    }

    #[test]
    fn events_are_laid_out_as_in_sdl_events_h() {
        assert_eq!(size_of::<RawEvent>(), 128);
        assert_eq!(offset_of!(RawDeviceEvent, which), 16);
        assert_eq!(offset_of!(RawButtonEvent, button), 20);
        assert_eq!(offset_of!(RawButtonEvent, down), 21);
        assert_eq!(offset_of!(RawAxisEvent, axis), 20);
        assert_eq!(offset_of!(RawAxisEvent, value), 24);
    }

    #[test]
    fn axes_are_up_positive_and_stay_in_range() {
        assert_eq!(Axis::LeftX.scaled(i16::MIN), -1.0);
        assert_eq!(Axis::LeftY.scaled(i16::MIN), 1.0);
        assert_eq!(Axis::RightY.scaled(i16::MAX), -1.0);
        assert_eq!(Axis::RightTrigger.scaled(i16::MAX), 1.0);
        assert_eq!(Axis::LeftTrigger.scaled(0), 0.0);
    }

    /// SDL's own path from a controller to the events, with one it simulates. The only test that starts SDL, which is
    /// the process's.
    #[test]
    fn a_controller_connects_is_played_and_goes() {
        let mut pads = Gamepads::new().expect("SDL starts");
        let desc = RawVirtual {
            version: size_of::<RawVirtual>() as u32,
            // SDL_JOYSTICK_TYPE_GAMEPAD.
            kind: 1,
            padding: 0,
            // The Xbox 360 pad of #652.
            vendor: 0x045e,
            product: 0x028e,
            axes: 6,
            buttons: 15,
            balls: 0,
            hats: 0,
            touchpads: 0,
            sensors: 0,
            padding2: [0; 2],
            button_mask: 0,
            axis_mask: 0,
            name: c"Paragon test pad".as_ptr(),
            rest: [std::ptr::null(); 11],
        };
        // SAFETY: `desc` is SDL's structure, copied by the call.
        let id = unsafe { SDL_AttachVirtualJoystick(&raw const desc) };
        assert_ne!(id, 0, "{}", last_error());
        // SAFETY: the virtual controller exists.
        let joystick = unsafe { SDL_OpenJoystick(id) };
        assert!(!joystick.is_null(), "{}", last_error());

        // Other controllers may be plugged into the machine the test runs on.
        let mut poll = || {
            let mut out = Vec::new();
            pads.poll(&mut out);
            out.retain(|event| event.pad == id);
            out.into_iter().map(|event| event.change).collect::<Vec<_>>()
        };
        let connected = poll();
        let Some(Change::Connected(info)) = connected.first() else {
            panic!("no connection first: {connected:?}");
        };
        assert_eq!(info.family, Some(Family::Xbox));
        assert_eq!((info.vendor, info.product), (Some(0x045e), Some(0x028e)));

        // X, the left button of the four.
        // SAFETY: `joystick` is open.
        assert!(unsafe { SDL_SetJoystickVirtualButton(joystick, 2, true) });
        assert_eq!(poll(), [Change::Button(Button::West, true)]);
        // SAFETY: `joystick` is open.
        unsafe {
            assert!(SDL_SetJoystickVirtualButton(joystick, 2, false));
            assert!(SDL_SetJoystickVirtualAxis(joystick, 1, i16::MIN));
            assert!(SDL_SetJoystickVirtualAxis(joystick, 5, i16::MAX));
        }
        let played = poll();
        assert!(played.contains(&Change::Button(Button::West, false)));
        assert!(played.contains(&Change::Axis(Axis::LeftY, 1.0)));
        assert!(played.contains(&Change::Axis(Axis::RightTrigger, 1.0)));

        // SAFETY: `joystick` is open and not used again.
        unsafe {
            SDL_CloseJoystick(joystick);
            assert!(SDL_DetachVirtualJoystick(id));
        }
        assert_eq!(poll().last(), Some(&Change::Disconnected));
    }
}
