//! Ruffle playing one of the game's movies (issue #19): the navigator that gives it other movies from the install, the
//! engine's side of `fscommand` and `ExternalInterface`, and the pointer.

use crate::bridge::{self, Init};
use crate::ime::{self, Imm};
use crate::input::{self, EventKind, MovieInput};
use crate::layers::{Layers, MovieTarget};
use crate::sticky::{self, SetType, Sticky};
use crate::tokens::{self, Pending};
use paragon_core::gui::tree::observer::{TokenObserver, Walk};
use ruffle_core::backend::log::LogBackend;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullExecutor, NullSpawner, OwnedFuture, Request, SuccessResponse,
};
use ruffle_core::backend::ui::FontDefinition;
use ruffle_core::events::{
    ImeEvent, KeyCode, KeyDescriptor, KeyLocation, LogicalKey, MouseButton, NamedKey, PhysicalKey, TextControlCode,
};
use ruffle_core::external::{ExternalInterfaceProvider, FsCommandProvider, Value};
use ruffle_core::font::FontFileData;
use ruffle_core::indexmap::IndexMap;
use ruffle_core::loader::Error as LoadError;
use ruffle_core::tag_utils::SwfMovieData;
use ruffle_core::{Player, PlayerBuilder, PlayerEvent, StageAlign, StageScaleMode, ViewportDimensions};
use ruffle_render::backend::RenderBackend;
use ruffle_render_wgpu::backend::WgpuRenderBackend;
use ruffle_render_wgpu::descriptors::Descriptors;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use url::{ParseError, Url};

fn debug_enabled() -> bool {
    static DEBUG: OnceLock<bool> = OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("PARAGON_GUI_DEBUG").is_some())
}

pub use crate::bridge::Init as InitValue;
pub use ruffle_core::external::Value as ExternalValue;
pub use wgpu;

/// The GPU a movie is drawn on: Bevy's own (its wgpu is Ruffle's, 30), so a frame is a texture on the same device.
#[derive(Clone)]
pub struct Device {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// Ruffle's descriptors of a device (its shaders, bind group layouts, samplers and its pipelines by target format),
/// made once and shared by the movies drawn on it, as its backends are made to share them (an `Arc`): each movie made
/// its own, the shaders compiled again for each (issue #93). Made again for another device.
fn descriptors(device: Device) -> Arc<Descriptors> {
    static MADE: Mutex<Option<(wgpu::Device, Arc<Descriptors>)>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((on, descriptors)) = &*made
        && *on == device.device
    {
        return descriptors.clone();
    }
    let _phase = paragon_assets::profile::phase("gui Descriptors::new");
    let descriptors = Arc::new(Descriptors::new(
        device.instance,
        device.adapter,
        device.device.clone(),
        device.queue,
    ));
    *made = Some((device.device, descriptors.clone()));
    descriptors
}

/// What the engine does when a movie calls it: `fscommand(name, args)`, or `ExternalInterface.call(name, ...)`.
pub trait Host {
    /// An `fscommand`. The answer is what the game puts in `_root.fsc_retval` (a number, a string or an array) for the
    /// script to read right after; none leaves what the script set there itself.
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply>;
    /// An `ExternalInterface.call`, answered with the value it returns.
    fn external(&mut self, name: &str, args: &[Value]) -> Value;
}

/// What an fscommand answers: `_root.fsc_retval`, and `_root.fsc_retval2` (the tactics' ids).
pub struct Reply(pub Value, pub Option<Value>);

impl From<Value> for Reply {
    fn from(value: Value) -> Self {
        Self(value, None)
    }
}

/// The movie's other files by their URL as the movie gives it: `gfxfontlib.swf` as SWF, or `img://name.dds` as a PNG.
pub type Files = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

impl Observers {
    /// A new observer, or an old one's token changed (it keeps its place). `AddTokenObserver` (0x0051A3C0, DAOLib
    /// dev/GUI.md): a label already held gives its observer's id back and keeps the first path, the movie then storing
    /// the new callback under that id so that the earlier one goes quiet; it is resolved again, so a value is delivered
    /// at once (inferred: that the re-resolve delivers). Else a new observer, its id counting down from 0x7FFFFFFE
    /// (0x0051A109, 0x0051A414).
    fn legacy(&mut self, label: Option<String>, path: &str) -> i64 {
        if let Some(label) = &label
            && let Some(held) = self.list.iter_mut().find(|o| o.label.as_ref() == Some(label))
        {
            held.token.refresh();
            return held.id;
        }
        self.next_legacy += 1;
        let id = 0x7FFF_FFFF - self.next_legacy;
        // A new observer under its own label and id, no delay (0x0051A440 to 0x0051A483). Not through `add`: that is
        // `AddTokenObserverWithID` 0x0051A4A0, which writes the label map under "_cb" and the id, as this function does
        // not.
        self.list.push(Observer {
            id,
            label,
            token: TokenObserver::new(path, 0.0),
        });
        id
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: the observer held under `label` (any one's, a batch observer's "_cb"
    /// and id too) is dropped, from the label's map and the id's (0x0051ABA0, 0x0051ABA8), so it is told nothing more
    /// and its id and label are free; a label not held does nothing.
    fn remove_token_observer(&mut self, label: &str) {
        if let Some(at) = self.list.iter().position(|o| o.label.as_deref() == Some(label)) {
            self.list.remove(at);
        }
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer held under `id` is dropped, from the label's map
    /// and the id's (0x0051ABE7, 0x0051ABF3), so it is told nothing more and its id and label are free; an id not held
    /// does nothing.
    fn remove_token_observer_by_id(&mut self, id: i64) {
        self.list.retain(|o| o.id != id);
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: every observer the id map holds is deleted, in the map's order
    /// (0x0051927D), and the map is emptied (its nodes erased at 0x0051929B, its size set to 0 at 0x005192A9), left as
    /// a new one is: an id held before is held no more, and may be added again. `GuiMovie::Reset` 0x0051A2F0 runs it on
    /// the movie's map (+0x84, 0x0051A38C) for a movie about to be destroyed. The count `legacy` keeps is not this
    /// map's and is left as it is.
    ///
    /// Not ported: an entry whose observer is null is passed over (0x00519274), which no entry is: only
    /// `AddTokenObserverWithID` 0x0051A4A0 writes them (0x0051A569), each a new observer. The checked iterator's
    /// `_invalid_parameter_noinfo` calls (0x00519253, 0x00519260, 0x0051926A) never run, the iterator being this map's
    /// own from its begin to its end. The engine's label map (+0x3C) is not this function's: `Reset`, its one caller,
    /// has emptied it just before (0x0051A35C); here the one list is both maps, so the labels go with it.
    fn delete_token_observers_by_id(&mut self) {
        self.list.clear();
    }

    /// `GuiMovie::Reset` 0x0051A2F0, the token observers' part: the label map (+0x3C) is emptied (its list cleared at
    /// 0x0051A35C, its buckets made anew at 0x0051A376), then every observer is deleted and the id map (+0x84) emptied
    /// (`DeleteTokenObserversByID` 0x00519230, 0x0051A38C). No label and no id is held after, and each may be added
    /// again. The count `AddTokenObserver` 0x0051A3C0 gives its ids from (+0x98) is not written, so `next_legacy`
    /// stays. Here the one list is both maps, and deleting the observers empties both.
    ///
    /// Not ported: `RemoveFromRenderer` 0x005187F0 (0x0051A317) takes the view out of the renderer's list, which
    /// Paragon has none of: the host gives a closed movie no frame (see `pointer::hide_movie`). The `ScopedLock` on
    /// `g_observerMutex` (0x0051A327 to 0x0051A3A4, locked at 0x0051A352 when `g_graphics`' slot +0xF4 answers true)
    /// keeps the renderer's thread out while the maps change; these observers are on the one thread that owns the
    /// player, behind a `RefCell`. The 9 passed at 0x0051A36D and the 1s written to +0x5C and +0x60 (0x0051A386,
    /// 0x0051A389) are the hash map's own new state (bucket count, mask, max index), which a `Vec` has none of. The 0
    /// written to +0x38 (0x0051A395) is read by no one: each caller destroys the movie next (`RemoveUnshownMovies`
    /// 0x00515320 at 0x00515518, `StopAllMovies` 0x005151F0 at 0x0051525F).
    fn reset(&mut self) {
        self.delete_token_observers_by_id();
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: each id of `TokenManager.RemoveTokenObserverBatchData`,
    /// in order, has its observer removed (`RemoveTokenObserverByID` 0x0051ABC0, 0x0051AD3B). Answers whether the batch
    /// held anything, so that the movie's variable is emptied (0x0051AD6B); an empty batch is left as it is
    /// (0x0051AC79).
    fn process_remove_token_observer_batch(&mut self, batch: &[Value]) -> bool {
        for value in batch {
            if let Value::Number(n) = value {
                self.remove_token_observer_by_id(*n as i64);
            }
        }
        !batch.is_empty()
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: `TokenManager.AddTokenObserverBatchData` read as whole
    /// triples of id, token path and delay (its size divided by 3, rounded down, 0x0051A90F to 0x0051A91C, is the
    /// loop's count). Each triple whose path is a string (type 4, 0x0051AA65) adds or updates its observer
    /// (`AddTokenObserverWithID` 0x0051A4A0, 0x0051AAE4), the id cut toward zero (the FPU's rounding set to chop,
    /// 0x0051AA2F) and the delay made a float (0x0051AAD3); the others are passed over. Answers the ids added, in
    /// order, and so that the batch is emptied after (its size set to 0, 0x0051AB33); a batch holding no whole triple
    /// answers none and is left as it is (0x0051A936).
    ///
    /// Not ported: only the low dword of the cut id is kept (0x0051AA42), so an id below 0 or past 0xFFFFFFFF would
    /// wrap; the ids are the movie's own count of its callbacks, none of which is either, and the id stays an `i64`
    /// as every observer's is here. The id's and the delay's types are not looked at (the double at +8 is read whatever
    /// the value is, 0x0051AA20 and 0x0051AACB), so one that is no number would be read from bytes that are not a
    /// number's: the movie's id is always a number, and a triple without one is passed over here; a delay that is no
    /// number (the movie's undefined `a_fUpdateDelay`) is none (`delay_of`). The scratch vector the array is copied
    /// into (+0xC4, resized at 0x0051A948, filled through the view's slot +0x40 at 0x0051A9C3) and its bounds checks
    /// with their default value (0x00C313D0) are how the exe reads the array, which here is the slice; the view's
    /// reference released after each use (slot +0x4) is Rust's ownership.
    fn process_add_token_observer_batch(&mut self, batch: &[Value]) -> Option<Vec<i64>> {
        if batch.len() < 3 {
            return None;
        }
        let mut ids = Vec::new();
        let (triples, _) = batch.as_chunks::<3>();
        for triple in triples {
            if let [Value::Number(id), Value::String(path), delay] = triple {
                let id = id.trunc() as i64;
                self.add(id, path.clone(), delay_of(delay));
                ids.push(id);
            }
        }
        Some(ids)
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held (`HasTokenObserverWithID` 0x005191E0, 0x0051A4DC)
    /// keeps its observer, label, delay and wait, takes the new path (0x0051A59D; this branch never loads the delay
    /// argument) and is refreshed (0x0051A5A4), so its value is told again. An id not held gets a new observer of the
    /// path and delay (0x0051A538), put in the label map under "_cb" and the id (0x0051A550) and in the id map
    /// (0x0051A569), and refreshed (0x0051A56B). The label map's `operator[]` overwrites the entry: an observer
    /// `AddTokenObserver` 0x0051A3C0 had put under that same label is no longer found by it, and stays held under its
    /// own id. Here the one list is both maps, so that observer's `label` is taken from it.
    ///
    /// Not ported: the id returned (0x0051A5A9), which neither caller reads (`ProcessAddTokenObserverBatch` 0x0051A8B0
    /// overwrites EAX after 0x0051AAE4, `GuiExternal::AddTokenObserverWithID` 0x0051CEA0 answers its own copy). The
    /// null observer of a failed `operator new` (0x0051A521) and the null check on a held one (0x0051A597), which only
    /// that failure could store: Rust aborts there. An observer whose label was taken over still carries the label's
    /// text in the engine (+0x80), so `RemoveTokenObserverByID` 0x0051ABC0 on it erases the new observer's label entry
    /// (0x0051ABE7): that is that function's, and no text is kept here for it.
    fn add(&mut self, id: i64, path: String, delay: f32) {
        if let Some(entry) = self.list.iter_mut().find(|o| o.id == id) {
            entry.token.retarget(path);
        } else {
            let label = tokens::batch_label(id);
            for other in &mut self.list {
                if other.label.as_ref() == Some(&label) {
                    other.label = None;
                }
            }
            self.list.push(Observer {
                id,
                label: Some(label),
                token: TokenObserver::new(path, delay),
            });
        }
    }
}

/// A movie's token observer (`GUI::ScaleformTokenObserver` 0x00524A80): its id and label, held by the movie's record
/// (`GuiMovie` +0x84, +0x3C), and the watched path, whose telling is core's
/// ([`paragon_core::gui::tree::observer::TokenObserver`]).
struct Observer {
    id: i64,
    /// The label `AddTokenObserver` was given: the engine keys these observers by it (`ScaleformManager` +0x3C).
    label: Option<String>,
    token: TokenObserver,
}

/// What the token observers keep (`TokenManager.AddTokenObserverBatchData`).
#[derive(Default)]
struct Observers {
    /// In the order they were registered: a later one is told later in a batch (the quickbar's expansion is told after
    /// its screen width, and so ends as the game leaves it).
    list: Vec<Observer>,
    /// How many observers `ExternalInterface.call("AddTokenObserver")` has added, whose ids the engine counts down from
    /// 0x7FFFFFFE.
    next_legacy: i64,
}

#[derive(Default)]
struct Shared {
    host: RefCell<Option<Box<dyn Host>>>,
    /// The answer to the last fscommand, read back by the script through `_root.fsc_retval` (see `bridge`).
    retval: RefCell<Option<Value>>,
    retval2: RefCell<Option<Value>>,
    observers: RefCell<Observers>,
    traces: RefCell<Vec<String>>,
    commands: RefCell<Vec<String>>,
}

struct Log(Rc<Shared>);

impl LogBackend for Log {
    fn avm_trace(&self, message: &str) {
        self.0.traces.borrow_mut().push(message.to_owned());
    }

    fn avm_warning(&self, message: &str) {
        self.0.traces.borrow_mut().push(format!("warning: {message}"));
    }
}

struct Fs(Rc<Shared>);

impl FsCommandProvider for Fs {
    fn on_fs_command(&self, command: &str, args: &str) -> bool {
        self.0.commands.borrow_mut().push(format!("{command}({args})"));
        // `GuiFSCommand::RemoveTokenObserver` 0x0051B570: the movie's own, its argument the label (0x0051B59C); it
        // answers nothing, `fsc_retval` left as it is.
        if command == "RemoveTokenObserver" {
            self.0.observers.borrow_mut().remove_token_observer(args);
            return true;
        }
        let answer = match self.0.host.borrow_mut().as_mut() {
            Some(host) => host.fscommand(command, args),
            None => None,
        };
        let (first, second) = match answer {
            Some(Reply(a, b)) => (Some(a), b),
            None => (None, None),
        };
        *self.0.retval.borrow_mut() = first;
        *self.0.retval2.borrow_mut() = second;
        true
    }
}

/// A batch triple's delay: a number, else (the movie's undefined `a_fUpdateDelay`) none.
fn delay_of(value: &Value) -> f32 {
    match value {
        Value::Number(n) if n.is_finite() => *n as f32,
        _ => 0.0,
    }
}

/// An empty or blank string, marked with a leading character 1 (the bridge takes it off): Ruffle hands a movie of SWF 8
/// or below the string "null" for it, which is Flash Player's, not the engine's.
fn marked(value: Value) -> Value {
    match value {
        Value::String(s) if s.trim().is_empty() => Value::String(format!("{}{s}", char::from(1))),
        other => other,
    }
}

struct External(Rc<Shared>);

impl ExternalInterfaceProvider for External {
    fn call_method(&self, _context: &mut ruffle_core::context::UpdateContext<'_>, name: &str, args: &[Value]) -> Value {
        if !name.starts_with("dao") && debug_enabled() {
            eprintln!("gui external {name} {args:?}");
        }
        // The bridge's own question: the last fscommand's answer.
        if name == bridge::RETVAL {
            return marked(self.0.retval.borrow_mut().take().unwrap_or(Value::Null));
        }
        if name == bridge::RETVAL2 {
            return marked(self.0.retval2.borrow_mut().take().unwrap_or(Value::Null));
        }
        // The old way to observe: the engine answers an id (its own count down from 0xFFFFFFFF, a movie's up from 0,
        // and the port's from 0x40000000) and delivers through the same batch.
        if name == "AddTokenObserver"
            && let Some(Value::String(path)) = args.get(2)
        {
            let label = match args.first() {
                Some(Value::String(label)) => Some(label.clone()),
                _ => None,
            };
            let id = self.0.observers.borrow_mut().legacy(label, path);
            self.0.traces.borrow_mut().push(format!("observe {id} {path}"));
            return Value::Number(id as f64);
        }
        match self.0.host.borrow_mut().as_mut() {
            Some(host) => marked(host.external(name, args)),
            None => Value::Undefined,
        }
    }

    fn on_callback_available(&self, _name: &str) {}

    fn get_id(&self) -> Option<String> {
        None
    }
}

struct Response {
    url: String,
    data: Vec<u8>,
    sent: bool,
}

impl SuccessResponse for Response {
    fn url(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.url)
    }

    fn set_url(&mut self, url: String) {
        self.url = url;
    }

    fn body(self: Box<Self>) -> OwnedFuture<Vec<u8>, LoadError> {
        Box::pin(async move { Ok(self.data) })
    }

    fn text_encoding(&self) -> Option<&'static encoding_rs::Encoding> {
        None
    }

    fn status(&self) -> u16 {
        200
    }

    fn redirected(&self) -> bool {
        false
    }

    fn next_chunk(&mut self) -> OwnedFuture<Option<Vec<u8>>, LoadError> {
        let chunk = if self.sent {
            None
        } else {
            self.sent = true;
            Some(std::mem::take(&mut self.data))
        };
        Box::pin(async move { Ok(chunk) })
    }

    fn expected_length(&self) -> Result<Option<u64>, LoadError> {
        Ok(Some(self.data.len() as u64))
    }
}

struct Navigator {
    spawner: NullSpawner,
    files: Files,
}

impl NavigatorBackend for Navigator {
    fn navigate_to_url(&self, _url: &str, _target: &str, _vars: Option<(NavigationMethod, IndexMap<String, String>)>) {}

    fn fetch(&self, request: Request) -> OwnedFuture<Box<dyn SuccessResponse>, ErrorResponse> {
        let url = request.url().to_owned();
        let name = url.rsplit('/').next().unwrap_or("").to_owned();
        let data = (self.files)(&url);
        if debug_enabled() {
            eprintln!("gui fetch {url}: {}", data.as_ref().map_or(-1, |d| d.len() as i64));
        }
        Box::pin(async move {
            match data {
                Some(data) => Ok(Box::new(Response { url, data, sent: false }) as Box<dyn SuccessResponse>),
                None => Err(ErrorResponse {
                    error: LoadError::FetchError(format!("no file {name}")),
                    url,
                }),
            }
        })
    }

    fn resolve_url(&self, url: &str) -> Result<Url, ParseError> {
        Url::parse("game:///")?.join(url)
    }

    fn spawn_future(&mut self, future: OwnedFuture<(), LoadError>) {
        self.spawner.spawn_local(future);
    }

    fn pre_process_url(&self, url: Url) -> Url {
        url
    }

    fn connect_socket(
        &mut self,
        _host: String,
        _port: u16,
        _timeout: Duration,
        _handle: ruffle_core::socket::SocketHandle,
        _receiver: async_channel::Receiver<Vec<u8>>,
        _sender: async_channel::Sender<ruffle_core::socket::SocketAction>,
    ) {
    }
}

/// A movie, playing.
pub struct Gui {
    player: Arc<Mutex<Player>>,
    executor: NullExecutor,
    shared: Rc<Shared>,
    preloaded: bool,
    /// What the movie root keeps of the engine's input: the focus flag, the keys down, the toggle keys (`input.rs`).
    input: MovieInput,
    /// The key codes sent down to the player and not yet up: what a loss of focus lets go of.
    sent_down: BTreeSet<u32>,
    /// The toggle keys as the player has them (Ruffle flips one on each press of its key), each (toggled, held), in the
    /// order of `LOCKS`.
    locks: [(bool, bool); 3],
    /// The variables kept for clips not yet made (`sticky.rs`), and the paths seen made since they were last absent.
    sticky: Sticky<Value>,
    appeared: HashSet<String>,
    /// The movie root's IMM32 block (`ime.rs`).
    imm: Imm,
}

/// The toggle keys: CapsLock, NumLock, ScrollLock.
const LOCKS: [u32; 3] = [input::CAPS_LOCK, input::NUM_LOCK, input::SCROLL_LOCK];

impl Drop for Gui {
    /// The actions the movie has queued (a call's from the engine that has not been ticked since, such as character
    /// creation's FinishSceneFromGame) run while the player can still be reached: Ruffle's own drop of the player runs
    /// them in its last update, where a script that loads a clip (MovieClipLoader.loadClip) asks for the player's
    /// handle and panics, the player being gone (#193: a clip event's handler, queued by the last update, loading a
    /// clip as the movie was closed). What that update queues after its actions (the clip and button events of its
    /// mouse step) is dropped unrun, so the player's own drop has nothing of the movie's to run.
    ///
    /// Then the movie's token observers are reset, as `GuiMovie::Reset` 0x0051A2F0 does for a movie about to be
    /// destroyed: labels and ids are let go, those the last actions added too.
    fn drop(&mut self) {
        if let Ok(mut player) = self.player.lock() {
            player.update(|_| ());
            player.mutate_with_update_context(|context| while context.action_queue.pop_action().is_some() {});
        }
        self.shared.observers.borrow_mut().reset();
    }
}

/// The scale the engine gives a movie's view, as Ruffle's `scale_factor` (stage = viewport / factor, drawn at the
/// factor): 1 from 1024 by 768 up, and on a smaller view the one that makes the stage at least 1024 by 768, the
/// interface drawn smaller. `FUN_005111B0` (GOG; address library ID 6589, unnamed), run when a view is made and on each
/// resize, sets NoScale (view slot 0x58, 0) and a viewport (slot 0x50) over the window carrying a scale s: with the
/// width under 1024 or the height under 768, 1024 / width when width / height <= 4/3 (the float at 0x00BF6154), else
/// 768 / height; otherwise 1. The viewport's scale divides what is drawn: seen in the game at 1280 by 720 (s = 1.0667),
/// the inventory's book 878 pixels wide against 938 at 1280 by 800, 0.9375 = 1 / s. So the factor is 1 / s. The
/// viewport's AspectRatio, the display's pixel aspect (`[0x184]` of the driver manager), is 1 in a window: inferred for
/// a full screen.
pub fn view_scale(size: (u32, u32)) -> f64 {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let s = if size.0 >= 1024 && size.1 >= 768 {
        1.0
    } else if size.0 as f32 / size.1.max(1) as f32 <= 1.333_333_4_f32 {
        1024.0 / w
    } else {
        768.0 / h
    };
    1.0 / s
}

impl Gui {
    /// Plays `swf` (a movie made by `gfx::to_swf`) into `renderer`, `size` pixels. `files` serves its other movies.
    pub fn new(
        renderer: Box<dyn RenderBackend>,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
    ) -> Result<Self, String> {
        let swf = bridge::inject(swf, init)?;
        let shared = Rc::new(Shared::default());
        *shared.host.borrow_mut() = host;
        let executor = NullExecutor::new();
        let movie = SwfMovieData::from_data(&swf, format!("game:///{name}"), None, None).map_err(|e| e.to_string())?;
        let player = PlayerBuilder::new()
            .with_boxed_renderer(renderer)
            .with_log(Log(shared.clone()))
            .with_navigator(Navigator {
                spawner: executor.spawner(),
                files,
            })
            .with_fs_commands(Box::new(Fs(shared.clone())))
            .with_external_interface(Box::new(External(shared.clone())))
            .with_viewport_dimensions(size.0, size.1, view_scale(size))
            // The engine's: the view is the window, NoScale, centred (SetViewScaleMode(0), SetViewAlignment(0)), at
            // `view_scale`; the movies lay themselves out against Stage.width and Stage.height.
            .with_scale_mode(StageScaleMode::NoScale, true)
            .with_align(StageAlign::empty(), true)
            .with_movie(movie)
            .with_autoplay(true)
            .with_quality(quality())
            .build();
        if debug_enabled() {
            eprintln!(
                "gui {name}: {}",
                player.lock().unwrap().renderer_mut().debug_info().replace('\n', "; ")
            );
        }
        // The movies' own stage colour (grey) is not part of the interface: over the game, only what they draw shows.
        player
            .lock()
            .unwrap()
            .set_background_color(Some(ruffle_core::Color::TRANSPARENT));
        // A new movie has no pointer until it is told of one (`mouse_move`, `mouse_button`): Ruffle's would be at the
        // stage's corner, and what the movie's frames make there would be rolled over.
        player.lock().unwrap().set_mouse_in_stage(false);
        Ok(Self {
            player,
            executor,
            shared,
            preloaded: false,
            input: MovieInput::default(),
            sent_down: BTreeSet::new(),
            locks: [(false, false); 3],
            sticky: Sticky::default(),
            appeared: HashSet::new(),
            imm: Imm::present(),
        })
    }

    /// Plays `swf` on `device`, `size` pixels: into a texture of its own (`texture`), or over the game's frame with the
    /// other movies while `layers` says so, in `place` among them.
    pub fn on_device(
        device: Device,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        (layers, place): (Layers, usize),
    ) -> Result<Self, String> {
        let descriptors = descriptors(device);
        let target = MovieTarget::new(&descriptors.device, size, layers, place);
        let backend = {
            let _phase = paragon_assets::profile::phase("gui WgpuRenderBackend::new");
            WgpuRenderBackend::new(descriptors, target).map_err(|e| e.to_string())?
        };
        let _phase = paragon_assets::profile::phase("gui Gui::new");
        Self::new(Box::new(backend), swf, name, size, files, host, init)
    }

    fn with_backend<R>(&mut self, f: impl FnOnce(&mut WgpuRenderBackend<MovieTarget>) -> R) -> Option<R> {
        self.with_player(|p| {
            let renderer: &mut dyn std::any::Any = p.renderer_mut();
            renderer.downcast_mut::<WgpuRenderBackend<MovieTarget>>().map(f)
        })
    }

    /// The texture the movie is drawn in when it is not drawn over the frame (Rgba8Unorm). It is a new one after a
    /// `resize`.
    pub fn texture(&mut self) -> Option<wgpu::Texture> {
        self.with_backend(|b| b.target().texture())
    }

    /// Advances by `ms` milliseconds: runs the movie's frames and the loads it waits for.
    pub fn tick(&mut self, ms: f64) {
        let mut player = self.player.lock().unwrap();
        if !self.preloaded {
            self.preloaded = player.preload(&mut ruffle_core::limits::ExecutionLimit::none());
            if self.preloaded {
                // As CreateMovieView does (Advance(0)): the first frame's scripts run before the engine calls in.
                player.run_frame();
            }
            drop(player);
            self.executor.run();
            return;
        }
        player.tick(ruffle_core::FloatDuration::from_millis(ms));
        drop(player);
        self.executor.run();
        self.apply_sticky();
    }

    /// `FUN_00958480`, a clip made at a path with variables kept for it: the engine sets them as the clip is made; here
    /// a path that resolves after it did not (Ruffle has no hook on a clip's creation) is the clip made. The variables
    /// not permanent are dropped as they are set; a permanent one is set again for the next clip made there.
    fn apply_sticky(&mut self) {
        if self.sticky.is_empty() {
            return;
        }
        for path in self.sticky.paths() {
            if !self.resolves(&path) {
                self.appeared.remove(&path);
                continue;
            }
            if !self.appeared.insert(path.clone()) {
                continue;
            }
            for (name, value) in self.sticky.resolve(&path) {
                self.call_bridge(bridge::SET, vec![Value::String(format!("{path}.{name}")), value]);
            }
        }
    }

    /// Whether a path resolves in the movie (`FUN_00930D20`, the target `GFxMovieRoot::SetVariable` 0x0095A3B0 needs):
    /// `daoGet` answers something. A clip crosses the external interface as null (Ruffle's conversion of a display
    /// object), so a null is a clip when it has a target (`_target`, which only a clip has); otherwise it is a variable
    /// set to null, no target.
    pub fn resolves(&mut self, path: &str) -> bool {
        match self.get_variable(path) {
            Value::Undefined => false,
            Value::Null => matches!(self.get_variable(&format!("{path}._target")), Value::String(_)),
            _ => true,
        }
    }

    /// A font for text that names it (the game's `$BodyFont` is "Dragon Text", `$TitleFont` is "Nogard"): the TTF
    /// registered under `names`, in each style, as `GFxFontMap` maps them.
    pub fn register_font(&mut self, names: &[&str], ttf: &[u8]) {
        let data: Arc<dyn AsRef<[u8]>> = Arc::new(ttf.to_vec());
        let mut player = self.player.lock().unwrap();
        for name in names {
            for (is_bold, is_italic) in [(false, false), (true, false), (false, true), (true, true)] {
                player.register_device_font(FontDefinition::FontFile {
                    name: (*name).to_owned(),
                    is_bold,
                    is_italic,
                    data: FontFileData::new_shared(data.clone()),
                    index: 0,
                });
            }
        }
    }

    /// Gives the movie's picture exported as `name` the texture `texture` (Rgba8Unorm, on the movie's device) in place
    /// of its own, as the engine gives a movie's image resource a render target of its own (0x0051A5D0): the movie's
    /// shapes draw whatever is drawn into the texture, stretched over the picture's own size. Once the movie is loaded
    /// (`is_ready`) and before its first frame is drawn: false when the movie has no such picture or has drawn it.
    pub fn bind_bitmap(&mut self, name: &str, texture: wgpu::Texture) -> bool {
        self.with_player(|player| {
            let renderer: &mut dyn std::any::Any = player.renderer_mut();
            let Some(backend) = renderer.downcast_mut::<WgpuRenderBackend<MovieTarget>>() else {
                return false;
            };
            let handle = backend.register_texture(texture);
            player.set_bitmap_handle(name, handle)
        })
    }

    /// The engine's side, after the player is made.
    pub fn set_host(&mut self, host: Box<dyn Host>) {
        *self.shared.host.borrow_mut() = Some(host);
    }

    pub fn is_ready(&self) -> bool {
        self.preloaded
    }

    /// Whether the movie has changed since it was last drawn (a frame run, an event, the view): `Player::needs_render`.
    pub fn needs_render(&self) -> bool {
        self.player.lock().unwrap().needs_render()
    }

    /// While the movies are drawn over the frame: the last frame was drawn to be replayed each frame (its blend modes
    /// act on the scene), so it must be drawn again for each.
    pub fn replays(&mut self) -> bool {
        self.with_backend(|b| b.target().replays()).unwrap_or(false)
    }

    /// While the movies are drawn over the frame: the movie's kept picture is laid over this frame (layers.rs), drawn
    /// again or not. False when the last frame was not drawn to be kept.
    pub fn show_kept(&mut self) -> bool {
        self.with_backend(|b| b.target().show_kept()).unwrap_or(false)
    }

    pub fn render(&mut self) {
        // The staging belts of the frames the render world has submitted since, free again (layers.rs).
        self.with_backend(|b| {
            let done = b.target().take_done();
            b.recall_staging(done);
        });
        self.player.lock().unwrap().render();
    }

    /// The renderer, for what a target gives (`capture_frame` on the offscreen one).
    pub fn with_player<R>(&mut self, f: impl FnOnce(&mut Player) -> R) -> R {
        f(&mut self.player.lock().unwrap())
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        self.player.lock().unwrap().set_viewport_dimensions(ViewportDimensions {
            width: size.0,
            height: size.1,
            scale_factor: view_scale(size),
        });
    }

    pub fn mouse_move(&mut self, x: f64, y: f64) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        let mut player = self.player.lock().unwrap();
        player.set_mouse_in_stage(true);
        player.handle_event(PlayerEvent::MouseMove { x, y });
    }

    /// A button (0 left, 1 right, 2 middle, as the engine numbers them) pressed or released.
    pub fn mouse_button(&mut self, x: f64, y: f64, button: u8, down: bool) -> bool {
        if !self.input.admit(EventKind::Mouse, 0) {
            return false;
        }
        let mut player = self.player.lock().unwrap();
        player.set_mouse_in_stage(true);
        let button = match button {
            0 => MouseButton::Left,
            1 => MouseButton::Right,
            _ => MouseButton::Middle,
        };
        let event = if down {
            PlayerEvent::MouseDown {
                x,
                y,
                button,
                index: None,
            }
        } else {
            PlayerEvent::MouseUp { x, y, button }
        };
        player.handle_event(event)
    }

    /// The wheel, in notches (the engine gives the front movie 3.0 a notch).
    pub fn mouse_wheel(&mut self, notches: f64) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        self.player.lock().unwrap().handle_event(PlayerEvent::MouseWheel {
            delta: ruffle_core::events::MouseWheelDelta::Lines(notches),
        });
    }

    /// The engine's mouse event to the movie's `Mouse` listeners (`GFxMovieView::HandleEvent`'s down and up): `kind` is
    /// `onMouseDown` or `onMouseUp`, `button` 0 left, 1 right, 2 middle, +4 for a double click. The movies' listeners
    /// (`GUI.Element`'s) turn right and middle presses into `onPress(button)` on the topmost entity.
    pub fn mouse_event(&mut self, kind: &str, button: u8) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        self.call_bridge(
            bridge::MOUSE,
            vec![Value::String(kind.into()), Value::Number(f64::from(button))],
        );
    }

    /// Whether the mouse is over something of the movie that takes it (`Mouse.getTopMostEntity(false)` is one): the
    /// click is the interface's and not the world's.
    pub fn over(&mut self) -> bool {
        matches!(self.call_bridge(bridge::OVER, Vec::new()), Value::Bool(true))
    }

    /// The path of the topmost entity under the mouse (`Mouse.getTopMostEntity`), any clip with `all`, else one that
    /// takes the mouse; empty for none.
    pub fn top_entity(&mut self, all: bool) -> String {
        match self.call_bridge(bridge::TARGET, vec![Value::Bool(all)]) {
            Value::String(s) => s,
            _ => String::new(),
        }
    }

    /// Whether a visible shape of the movie is under the point, in the viewport's coordinates: the view's `HitTest(x,
    /// y, 3)` that `MoviesUnderPoint` (0x00515560) asks of each movie. The mouse is not moved to ask.
    pub fn hit_test(&mut self, x: i32, y: i32) -> bool {
        let (sx, sy) = self.viewport_to_stage(f64::from(x), f64::from(y));
        matches!(
            self.call_bridge(bridge::HIT, vec![Value::Number(sx), Value::Number(sy)]),
            Value::Bool(true)
        )
    }

    /// A viewport point in the stage's pixels. `GFxMovieRoot::HitTest` (vtable +0xA4, 0x00950870) maps the viewport
    /// point it is given through the view's own viewport transform (scale +0x70, +0x74, offset +0x78, +0x7C: 0x0095087E
    /// to 0x00950896) before it tests the levels, as a mouse event's point is mapped. Ruffle's is the stage's view
    /// matrix: the view's scale and, the view being NoScale and centred, the offset of a movie whose own frame is not
    /// the viewport's.
    pub fn viewport_to_stage(&mut self, x: f64, y: f64) -> (f64, f64) {
        let inverse = self
            .player
            .lock()
            .unwrap()
            .mutate_with_update_context(|context| context.stage.inverse_view_matrix());
        let stage = inverse * ruffle_core::swf::Point::from_pixels(x, y);
        (stage.x.to_pixels(), stage.y.to_pixels())
    }

    /// A key event of `SendKeysAndText` (0x00514C90), as the player takes it: the mapped code's key goes down or up,
    /// and a key that edits or moves in a text field is also the text control Ruffle takes for it (GFx edits from the
    /// key itself). Ruffle's key event carries no modifiers: Shift, Ctrl and Alt reach `Key.isDown` as keys of their
    /// own, which the raw input's records carry as the exe's do.
    pub fn key(&mut self, event: crate::keys::KeyEvent) {
        // `HandleEvent` 0x009503F0 takes every key code, not only the editing ones (0x009505CD): the focus flag's gate
        // and the toggle keys from the event's modifier byte (0x00950407, 0x00950438), then the key's bit in the
        // keyboard state (0x009505A1, 0x009505FD) before the movie is told.
        if !self.input.admit(EventKind::Key, event.modifiers) {
            return;
        }
        if event.down {
            self.input.key_down(event.code);
        } else {
            self.input.key_up(event.code);
        }
        if let Some((physical, logical, location, text)) = key_of(event.code) {
            let key = KeyDescriptor {
                physical_key: physical,
                logical_key: logical,
                key_location: location,
            };
            if event.down {
                self.send(PlayerEvent::KeyDown { key }, event.code, true);
                if let Some(code) = text {
                    self.player
                        .lock()
                        .unwrap()
                        .handle_event(PlayerEvent::TextControl { code });
                }
            } else {
                self.send(PlayerEvent::KeyUp { key }, event.code, false);
            }
        }
        self.sync_locks();
    }

    /// A key event to the player, with what the host keeps of it: the code held down, and the toggle key Ruffle flips
    /// on its press.
    fn send(&mut self, event: PlayerEvent, code: u32, down: bool) {
        self.player.lock().unwrap().handle_event(event);
        if down {
            self.sent_down.insert(code);
        } else {
            self.sent_down.remove(&code);
        }
        if let Some(i) = LOCKS.iter().position(|&l| l == code) {
            let (toggled, held) = &mut self.locks[i];
            if down && !*held {
                *toggled = !*toggled;
            }
            *held = down;
        }
    }

    /// The toggle keys of the movie root's keyboard state (`FUN_009B3CD0`) put into the player's: Ruffle flips one on
    /// each press of its key (the exe's `SetKeyDown` does not), so a toggle that differs while its key is up is pressed
    /// and let go. Ruffle gives an embedder no way to set `Key.isToggled` (its input state is private,
    /// `UpdateContext::input` a shared reference): the closest public way is this key event pair, which also tells a
    /// movie's `Key` listeners of the lock key, and a lock key held is toggled for the time it is down.
    fn sync_locks(&mut self) {
        for (i, code) in LOCKS.into_iter().enumerate() {
            let (toggled, held) = self.locks[i];
            if held || toggled == self.input.toggled(code) {
                continue;
            }
            if let Some((physical, logical, location, _)) = key_of(code) {
                let key = KeyDescriptor {
                    physical_key: physical,
                    logical_key: logical,
                    key_location: location,
                };
                self.send(PlayerEvent::KeyDown { key }, code, true);
                self.send(PlayerEvent::KeyUp { key }, code, false);
            }
        }
    }

    /// `OnFocus` (0x0094EAB0), what `HandleEvent` does for SetFocus (type 8, 0x0095047B) and KillFocus (type 9,
    /// 0x009506A2): the focus flag is kept, and a loss of focus resets the keyboard state, so `Key.isDown` and
    /// `Key.isToggled` answer false after it (the exe clears the bits and its queue of key events not yet told, without
    /// telling the listeners; Ruffle's input state being private, each key held is let go by a key up, which the
    /// movie's `Key` listeners are told). The player's own focus events are not sent: the exe's `OnFocus` leaves a text
    /// field's focus as it is.
    pub fn set_focus(&mut self, set: bool) {
        let kind = if set { EventKind::SetFocus } else { EventKind::KillFocus };
        if !self.input.admit(kind, 0) {
            return;
        }
        self.input.on_focus(set);
        if set {
            return;
        }
        for code in std::mem::take(&mut self.sent_down) {
            if let Some((physical, logical, location, _)) = key_of(code) {
                let key = KeyDescriptor {
                    physical_key: physical,
                    logical_key: logical,
                    key_location: location,
                };
                self.send(PlayerEvent::KeyUp { key }, code, false);
            }
        }
        self.sync_locks();
    }

    /// Whether the movie takes the engine's events: the focus flag (+0xAE9).
    pub fn focused(&self) -> bool {
        self.input.focused()
    }

    /// `Key.isDown(code)` as the movie root's keyboard state has it (the movie's own is Ruffle's).
    pub fn key_is_down(&self, code: u32) -> bool {
        self.input.is_down(code)
    }

    /// An IME message for the movie (`HandleEvent`'s type 14, 0x00950690, no IME manager being set: `FUN_009D64C0`),
    /// under the keyboard layout's language `layout`; `result` is what the input method gave as the result string when
    /// the message carries one. Answers 2 when it handled the message and 0 when not; asks of the focused text field
    /// what the exe does, as Ruffle's `ImeEvent` takes them: a composition set or cleared (`Preedit`) and text inserted
    /// over the selection (`Commit`).
    pub fn ime(&mut self, message: ime::Message, layout: u16, result: ime::ResultString) -> u32 {
        if !self.input.admit(EventKind::Ime, 0) {
            return 0;
        }
        let focus = self.player.lock().unwrap().mutate_with_update_context(|context| {
            // The focused character: an edit text (slot 0x94 answers 4), some other, or none (`FUN_009AE9F0`).
            if let Some(text) = context.focus_tracker.get_as_edit_text() {
                ime::Focus::Text {
                    editable: text.is_editable(),
                }
            } else if context.focus_tracker.get().is_some() {
                ime::Focus::Other
            } else {
                ime::Focus::Nothing
            }
        });
        let outcome = self.imm.handle(message, layout, focus, result);
        if let Some(code) = outcome.log {
            self.shared
                .traces
                .borrow_mut()
                .push(format!("Error: IMM32.DLL is not available, error code = 0x{code:X}"));
        }
        let mut player = self.player.lock().unwrap();
        for action in outcome.actions {
            let event = match action {
                ime::Action::ReplaceSelectionWithEmpty => ImeEvent::Commit(String::new()),
                ime::Action::BeginComposition => continue,
                ime::Action::ClearComposition | ime::Action::EndComposition => ImeEvent::Preedit(String::new(), None),
                ime::Action::Insert(text) => ImeEvent::Commit(text),
                ime::Action::SetComposition(c) => ImeEvent::Preedit(c.to_string(), Some((c.len_utf8(), c.len_utf8()))),
            };
            player.handle_event(PlayerEvent::Ime(event));
        }
        outcome.answer
    }

    /// A typed character, for the movie's text fields.
    pub fn text_input(&mut self, c: char) {
        if !self.input.admit(EventKind::Char, 0) {
            return;
        }
        // The character messages of the editing keys (backspace, tab, enter, escape, delete) are the keys' text
        // controls above.
        if c.is_control() {
            return;
        }
        self.player
            .lock()
            .unwrap()
            .handle_event(PlayerEvent::TextInput { codepoint: c });
    }

    /// What the movie traced (`trace()`, and the player's warnings), taken.
    pub fn take_traces(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.traces.borrow_mut())
    }

    /// The fscommands the movie sent, taken.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.commands.borrow_mut())
    }

    /// The token observers' round, as the engine does it each frame: `RemoveTokenObserverBatchData` first, then
    /// `AddTokenObserverBatchData` ([id, token, delay] triples, emptied), then every observer whose value has changed
    /// is delivered in `BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues`, and
    /// `TokenManager.PerformBatchTokenReplacements()` is invoked. `walk` is the data tree: what a path's walk reaches,
    /// the notices on its way and the value's text, none for a path that is not there (the movie then gets an empty
    /// string). `dt` is the frame's seconds, which an observer with a
    /// delay waits out. Returns how many values were delivered.
    ///
    /// The movie's side of the engine's: `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0 and
    /// `ProcessRemoveTokenObserverBatch` 0x0051AC10 read `TokenManager.AddTokenObserverBatchData` and
    /// `RemoveTokenObserverBatchData` (triples of id, path, delay; ids); `AddTokenObserverWithID` 0x0051A4A0 makes or
    /// updates the observer under the id (`HasTokenObserverWithID` 0x005191E0), `RemoveTokenObserver` 0x0051AB70 and
    /// `RemoveTokenObserverByID` 0x0051ABC0 drop one, `QueueTokenValue` 0x00519AA0 keeps the pending ids and values (a
    /// later value of a pending id overwrites it), and `DeliverTokens` 0x00519B00 sets
    /// `TokenManager.BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues` and invokes
    /// `TokenManager.PerformBatchTokenReplacements`. `GuiMovie::Reset` 0x0051A2F0 drops them all
    /// (`DeleteTokenObserversByID` 0x00519230), as a closed screen's `Gui` does when it is dropped. `HasTokenObserver`
    /// 0x00519340 is the label lookup `legacy` makes.
    pub fn pump_tokens(&mut self, dt: f32, walk: &mut dyn FnMut(&str) -> Walk) -> usize {
        let numbers = |v: Value| match v {
            Value::List(items) => items,
            _ => Vec::new(),
        };
        let removed = numbers(self.get_variable("TokenManager.RemoveTokenObserverBatchData"));
        let added = numbers(self.get_variable("TokenManager.AddTokenObserverBatchData"));
        if self
            .shared
            .observers
            .borrow_mut()
            .process_remove_token_observer_batch(&removed)
        {
            self.set_variable("TokenManager.RemoveTokenObserverBatchData", Value::List(Vec::new()));
        }
        // The batch's triples: id, token path, delay (0x0051A8B0).
        let ids = self
            .shared
            .observers
            .borrow_mut()
            .process_add_token_observer_batch(&added);
        if let Some(ids) = ids {
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
            let observers = self.shared.observers.borrow();
            for id in ids {
                if let Some(observer) = observers.list.iter().find(|o| o.id == id) {
                    self.shared
                        .traces
                        .borrow_mut()
                        .push(format!("observe {id} {}", observer.token.path()));
                }
            }
        }
        // The token's value now: a path that is not there is an empty string (the portraits of members that are not
        // there hide on it). A token that is there and blank is the engine's empty string (its string attributes are
        // made empty, as GameModeCutscene's `SubtitleText` ECString is, 0x006928A0), which Ruffle would make "null": it
        // is marked, and the bridge's daoSet takes the mark off the batch's values. ("null" showed as a blank key, as
        // the party picker's tooltip name, #147, kept the tutorial box faded, #162, and was a cutscene's subtitle in
        // the letterbox, #170.)
        let text_of = |told: Option<&str>| match told {
            Some(text) if text.trim().is_empty() => format!("{}{text}", char::from(1)),
            Some(text) => text.to_owned(),
            None => String::new(),
        };
        let mut pending = Pending::default();
        {
            let mut observers = self.shared.observers.borrow_mut();
            // Each observer's look (`TokenStringObserver::UpdateAll` 0x005C6430): told, it queues its value
            // (`OnTokenChanged` 0x00524BA0); the frame's time counts toward a delay here.
            for observer in &mut observers.list {
                if observer.token.update(walk(observer.token.path()), dt) {
                    pending.queue_token_value(observer.id, text_of(observer.token.told()));
                }
            }
        }
        tokens::deliver_tokens(&mut pending, |ids, values, pending| {
            let ids: Vec<Value> = ids.iter().map(|id| Value::Number(*id as f64)).collect();
            let values: Vec<Value> = values.iter().map(|v| Value::String(v.clone())).collect();
            self.set_variable("TokenManager.BatchTokenReplacementCallbackIDs", Value::List(ids));
            self.set_variable("TokenManager.BatchTokenReplacementValues", Value::List(values));
            self.invoke("TokenManager", "PerformBatchTokenReplacements", &[]);
            // A movie's callbacks may add observers: each queues its first value, which the next round gives.
            let more = numbers(self.get_variable("TokenManager.AddTokenObserverBatchData"));
            let Some(ids) = self
                .shared
                .observers
                .borrow_mut()
                .process_add_token_observer_batch(&more)
            else {
                return;
            };
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
            let mut observers = self.shared.observers.borrow_mut();
            for id in ids {
                if let Some(observer) = observers.list.iter_mut().find(|o| o.id == id)
                    && observer.token.update(walk(observer.token.path()), 0.0)
                {
                    pending.queue_token_value(observer.id, text_of(observer.token.told()));
                }
            }
        })
    }

    /// The engine setting a variable in the movie (`GFxMovieView::SetVariable`), by its path (`_root.a.b`).
    pub fn set_variable(&mut self, path: &str, value: Value) {
        self.set_variable_typed(path, value, SetType::Normal);
    }

    /// [`Self::set_variable`], answering whether the set took (its clip resolved).
    pub fn set_variable_took(&mut self, path: &str, value: Value) -> bool {
        self.set_variable_typed(path, value, SetType::Normal)
    }

    /// `GFxMovieRoot::SetVariable(path, value, setType)` (0x0095A3B0): the set is tried; its answer is whether it took
    /// (a path with a ':', '/' or '.' needs the clip it names to resolve, `FUN_00930D20`; a plain name always takes). A
    /// set that did not take is logged for a normal set (0x0093DA90's "Error: SetVariable failed: can't resolve the
    /// path"), and kept for the clip's making when `setType` is pending or permanent; a permanent set is kept whether
    /// it took or not (0x0095A4AE, 0x0095A4B3).
    pub fn set_variable_typed(&mut self, path: &str, value: Value, set_type: SetType) -> bool {
        // The player is behind a lock the closures cannot both borrow: the clip's resolving is asked first, the set
        // made after.
        let mut store = std::mem::take(&mut self.sticky);
        let mut to_set = None;
        let result = sticky::set_variable(
            &mut store,
            path,
            value,
            set_type,
            |target| self.resolves(target),
            |path, value| to_set = Some((path.to_owned(), value.clone())),
        );
        self.sticky = store;
        if let Some((path, value)) = to_set {
            self.call_bridge(bridge::SET, vec![Value::String(path), value]);
        }
        if let Some(line) = result.log {
            self.shared.traces.borrow_mut().push(line);
        }
        // A clip already there is not made again: its path is seen from now.
        if result.took
            && result.kept
            && let Some((key, _)) = sticky::sticky_key(path)
        {
            self.appeared.insert(key);
        }
        result.took
    }

    /// `GetVariable`.
    pub fn get_variable(&mut self, path: &str) -> Value {
        self.call_bridge(bridge::GET, vec![Value::String(path.into())])
    }

    /// `Invoke`: `method` of the object at `object` (`TokenManager`, `_root`) is called with `args` (up to six).
    pub fn invoke(&mut self, object: &str, method: &str, args: &[Value]) -> Value {
        let mut all = vec![Value::String(object.into()), Value::String(method.into())];
        all.extend_from_slice(args);
        self.call_bridge(bridge::INVOKE, all)
    }

    fn call_bridge(&mut self, name: &str, args: Vec<Value>) -> Value {
        let value = self.player.lock().unwrap().call_internal_interface(name, args);
        self.executor.run();
        value
    }
}

/// The stage quality the movies are drawn at: 16x16 (as many samples as the adapter gives the texture, 8 here),
/// PARAGON_GUI_QUALITY (low, medium, high, best, 8x8, 16x16) for comparing. Ruffle draws text as shapes, smoothed only
/// by multisampling, where the game's Scaleform drew it from smoothed glyph textures; at Ruffle's default (high, 4
/// samples) the menus' text was visibly coarser than the game's at the same size, at 16x16 it is close (the user,
/// 2026-10-21: the font looked pixelated).
fn quality() -> ruffle_render::quality::StageQuality {
    use ruffle_render::quality::StageQuality;
    match std::env::var("PARAGON_GUI_QUALITY").as_deref().map(str::trim) {
        Ok("low") => StageQuality::Low,
        Ok("medium") => StageQuality::Medium,
        Ok("best") => StageQuality::Best,
        Ok("8x8") => StageQuality::High8x8,
        Ok("high") => StageQuality::High,
        _ => StageQuality::High16x16,
    }
}

/// The player's key for a GFx key code (what `MapKeyCode` 0x00510930 gives; GFx's codes are Flash's numbers for the
/// keys, which Ruffle's `KeyCode` names): its physical key, logical key, location, and the text control the key makes
/// in a text field. Letters (A to Z, 0x0051093A) and digits are their characters. None for a code Ruffle has no key
/// for.
fn key_of(code: u32) -> Option<(PhysicalKey, LogicalKey, KeyLocation, Option<TextControlCode>)> {
    use PhysicalKey as P;
    const DIGITS: [PhysicalKey; 10] = [
        P::Digit0,
        P::Digit1,
        P::Digit2,
        P::Digit3,
        P::Digit4,
        P::Digit5,
        P::Digit6,
        P::Digit7,
        P::Digit8,
        P::Digit9,
    ];
    const PADS: [PhysicalKey; 10] = [
        P::Numpad0,
        P::Numpad1,
        P::Numpad2,
        P::Numpad3,
        P::Numpad4,
        P::Numpad5,
        P::Numpad6,
        P::Numpad7,
        P::Numpad8,
        P::Numpad9,
    ];
    const LETTERS: [PhysicalKey; 26] = [
        P::KeyA,
        P::KeyB,
        P::KeyC,
        P::KeyD,
        P::KeyE,
        P::KeyF,
        P::KeyG,
        P::KeyH,
        P::KeyI,
        P::KeyJ,
        P::KeyK,
        P::KeyL,
        P::KeyM,
        P::KeyN,
        P::KeyO,
        P::KeyP,
        P::KeyQ,
        P::KeyR,
        P::KeyS,
        P::KeyT,
        P::KeyU,
        P::KeyV,
        P::KeyW,
        P::KeyX,
        P::KeyY,
        P::KeyZ,
    ];
    const FUNCTION: [(PhysicalKey, NamedKey); 15] = [
        (P::F1, NamedKey::F1),
        (P::F2, NamedKey::F2),
        (P::F3, NamedKey::F3),
        (P::F4, NamedKey::F4),
        (P::F5, NamedKey::F5),
        (P::F6, NamedKey::F6),
        (P::F7, NamedKey::F7),
        (P::F8, NamedKey::F8),
        (P::F9, NamedKey::F9),
        (P::F10, NamedKey::F10),
        (P::F11, NamedKey::F11),
        (P::F12, NamedKey::F12),
        (P::F13, NamedKey::F13),
        (P::F14, NamedKey::F14),
        (P::F15, NamedKey::F15),
    ];
    let named = |p, n| Some((p, LogicalKey::Named(n), KeyLocation::Standard, None));
    let character = |p: PhysicalKey, c: char| Some((p, LogicalKey::Character(c), KeyLocation::Standard, None));
    let numpad = |p: PhysicalKey, c: char| Some((p, LogicalKey::Character(c), KeyLocation::Numpad, None));
    let editing = |p, n, t| Some((p, LogicalKey::Named(n), KeyLocation::Standard, Some(t)));
    let key = KeyCode::from_code(code);
    let within = |first: KeyCode, last: KeyCode| (first.value()..=last.value()).contains(&code);
    if within(KeyCode::A, KeyCode::Z) {
        let at = (code - KeyCode::A.value()) as usize;
        return character(LETTERS[at], char::from(b'a' + at as u8));
    }
    if within(KeyCode::NUMBER_0, KeyCode::NUMBER_9) {
        let at = (code - KeyCode::NUMBER_0.value()) as usize;
        return character(DIGITS[at], char::from(b'0' + at as u8));
    }
    if within(KeyCode::NUMPAD_0, KeyCode::NUMPAD_9) {
        let at = (code - KeyCode::NUMPAD_0.value()) as usize;
        return numpad(PADS[at], char::from(b'0' + at as u8));
    }
    if within(KeyCode::F1, KeyCode::F15) {
        let (p, n) = FUNCTION[(code - KeyCode::F1.value()) as usize];
        return named(p, n);
    }
    match key {
        KeyCode::BACKSPACE => editing(P::Backspace, NamedKey::Backspace, TextControlCode::Backspace),
        KeyCode::TAB => named(P::Tab, NamedKey::Tab),
        KeyCode::ENTER => editing(P::Enter, NamedKey::Enter, TextControlCode::Enter),
        KeyCode::SHIFT => named(P::ShiftLeft, NamedKey::Shift),
        KeyCode::CONTROL => named(P::ControlLeft, NamedKey::Control),
        KeyCode::ALT => named(P::AltLeft, NamedKey::Alt),
        KeyCode::CAPS_LOCK => named(P::CapsLock, NamedKey::CapsLock),
        KeyCode::ESCAPE => named(P::Escape, NamedKey::Escape),
        KeyCode::SPACE => character(P::Space, ' '),
        KeyCode::PAGE_UP => named(P::PageUp, NamedKey::PageUp),
        KeyCode::PAGE_DOWN => named(P::PageDown, NamedKey::PageDown),
        KeyCode::END => named(P::End, NamedKey::End),
        KeyCode::HOME => named(P::Home, NamedKey::Home),
        KeyCode::LEFT => editing(P::ArrowLeft, NamedKey::ArrowLeft, TextControlCode::MoveLeft),
        KeyCode::UP => named(P::ArrowUp, NamedKey::ArrowUp),
        KeyCode::RIGHT => editing(P::ArrowRight, NamedKey::ArrowRight, TextControlCode::MoveRight),
        KeyCode::DOWN => named(P::ArrowDown, NamedKey::ArrowDown),
        KeyCode::INSERT => named(P::Insert, NamedKey::Insert),
        KeyCode::DELETE => editing(P::Delete, NamedKey::Delete, TextControlCode::Delete),
        KeyCode::NUMPAD_MULTIPLY => numpad(P::NumpadMultiply, '*'),
        KeyCode::NUMPAD_ADD => numpad(P::NumpadAdd, '+'),
        KeyCode::NUMPAD_SUBTRACT => numpad(P::NumpadSubtract, '-'),
        KeyCode::NUMPAD_DECIMAL => numpad(P::NumpadDecimal, '.'),
        KeyCode::NUMPAD_DIVIDE => numpad(P::NumpadDivide, '/'),
        KeyCode::NUM_LOCK => named(P::NumLock, NamedKey::NumLock),
        KeyCode::SCROLL_LOCK => named(P::ScrollLock, NamedKey::ScrollLock),
        KeyCode::SEMICOLON => character(P::Semicolon, ';'),
        KeyCode::EQUAL => character(P::Equal, '='),
        KeyCode::COMMA => character(P::Comma, ','),
        KeyCode::MINUS => character(P::Minus, '-'),
        KeyCode::PERIOD => character(P::Period, '.'),
        KeyCode::SLASH => character(P::Slash, '/'),
        KeyCode::BACKQUOTE => character(P::Backquote, '`'),
        KeyCode::LEFTBRACKET => character(P::BracketLeft, '['),
        KeyCode::BACKSLASH => character(P::Backslash, '\\'),
        KeyCode::RIGHTBRACKET => character(P::BracketRight, ']'),
        KeyCode::QUOTE => character(P::Quote, '\''),
        _ => None,
    }
}

#[cfg(test)]
mod observer_tests {
    use super::*;

    #[test]
    fn a_label_held_gives_its_first_observer_back() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("cb".into()), "A.B");
        assert_eq!(a, 0x7FFF_FFFE);
        let b = observers.legacy(Some("other".into()), "C.D");
        assert_eq!(b, 0x7FFF_FFFD);
        // The same label: the same id, the first path kept, the list not grown.
        assert_eq!(observers.legacy(Some("cb".into()), "E.F"), a);
        assert_eq!(observers.list.len(), 2);
        assert_eq!(observers.list[0].token.path(), "A.B");
        // No label: always a new one.
        assert_ne!(observers.legacy(None, "A.B"), observers.legacy(None, "A.B"));
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new label's id is the movie's count (+0x98, 0x7FFFFFFF from
    /// `GuiMovie::GuiMovie` 0x0051A109) taken down by one first (0x0051A414), so 0x7FFFFFFE and then 0x7FFFFFFD.
    #[test]
    fn add_token_observer_0x0051a3c0_counts_ids_down_from_0x7fffffff() {
        let mut observers = Observers::default();
        assert_eq!(observers.legacy(Some("a".into()), "A.B"), 0x7FFF_FFFE);
        assert_eq!(observers.legacy(Some("b".into()), "A.B"), 0x7FFF_FFFD);
        assert_eq!(observers.legacy(Some("c".into()), "A.B"), 0x7FFF_FFFC);
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer watches the given path, its delay 0.0 (0x0051A440).
    #[test]
    fn add_token_observer_0x0051a3c0_watches_the_path_without_delay() {
        let mut observers = Observers::default();
        let id = observers.legacy(Some("a".into()), "A.B");
        let o = observers.list.iter().find(|o| o.id == id).unwrap();
        assert_eq!(o.token.path(), "A.B");
        assert_eq!(o.token.delay(), 0.0);
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer is refreshed at once (0x0051A483): nothing has been told
    /// yet, so its first value is due in the round that follows, with no time passed.
    #[test]
    fn add_token_observer_0x0051a3c0_resolves_a_new_observer_at_once() {
        let mut observers = Observers::default();
        observers.legacy(Some("a".into()), "A.B");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a new observer is put under its label (0x0051A468), so the same label
    /// again finds it.
    #[test]
    fn add_token_observer_0x0051a3c0_holds_a_new_observer_under_its_label() {
        let mut observers = Observers::default();
        let id = observers.legacy(Some("a".into()), "A.B");
        assert_eq!(observers.list[0].label.as_deref(), Some("a"));
        assert_eq!(observers.legacy(Some("a".into()), "A.B"), id);
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held returns its observer's id (+0x9C, 0x0051A404), makes none
    /// and leaves the count alone: the next new label still gets the next id.
    #[test]
    fn add_token_observer_0x0051a3c0_uses_no_id_for_a_label_held() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        assert_eq!(observers.legacy(Some("a".into()), "A.B"), a);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.legacy(Some("b".into()), "A.B"), a - 1);
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held keeps its first path; only the callback is rebound
    /// (`ScaleformTokenObserver::Rebind` 0x00524B80 writes +0x64, not the path).
    #[test]
    fn add_token_observer_0x0051a3c0_keeps_a_held_labels_first_path() {
        let mut observers = Observers::default();
        observers.legacy(Some("a".into()), "A.B");
        observers.legacy(Some("a".into()), "C.D");
        assert_eq!(observers.list[0].token.path(), "A.B");
    }

    /// `GuiMovie::AddTokenObserver` 0x0051A3C0: a label held is refreshed again (`Rebind` 0x00524B80 calls `Refresh`
    /// 0x005C7CE0), so the value told before is told again though it has not changed.
    #[test]
    fn add_token_observer_0x0051a3c0_resolves_a_held_label_again() {
        let mut observers = Observers::default();
        observers.legacy(Some("a".into()), "A.B");
        tell(&mut observers.list[0], "x");
        observers.legacy(Some("a".into()), "A.B");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: the observer under the label is dropped, so no round tells it
    /// anything.
    #[test]
    fn remove_token_observer_0x0051ab70_drops_the_observer_under_the_label() {
        let mut observers = Observers::default();
        let id = observers.legacy(Some("a".into()), "A.B");
        observers.remove_token_observer("a");
        assert!(observers.list.iter().all(|o| o.id != id));
        assert!(observers.list.is_empty());
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: its id is erased too (the id map +0x84, 0x0051ABA0): an observer
    /// added later under that id is a new one, with the new path and nothing told yet.
    #[test]
    fn remove_token_observer_0x0051ab70_frees_the_id() {
        let mut observers = Observers::default();
        let id = observers.legacy(Some("a".into()), "A.B");
        tell(&mut observers.list[0], "x");
        observers.remove_token_observer("a");
        observers.add(id, "C.D".into(), 0.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert!(observers.list[0].token.is_unread());
        assert_eq!(observers.list[0].label, Some(tokens::batch_label(id)));
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: its label is erased (0x0051ABA8): `AddTokenObserver` with it makes a
    /// new observer, with the next id and the new path.
    #[test]
    fn remove_token_observer_0x0051ab70_frees_the_label() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        observers.remove_token_observer("a");
        let b = observers.legacy(Some("a".into()), "C.D");
        assert_eq!(b, a - 1);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: a label not held (`FindOrDefault` 0x00680000 gives the null default,
    /// 0x0051AB89) does nothing.
    #[test]
    fn remove_token_observer_0x0051ab70_does_nothing_for_a_label_not_held() {
        let mut observers = Observers::default();
        observers.remove_token_observer("a");
        assert!(observers.list.is_empty());
        let id = observers.legacy(Some("a".into()), "A.B");
        observers.remove_token_observer("b");
        observers.remove_token_observer("A");
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, id);
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70: only the observer under the label goes; the others keep their
    /// places.
    #[test]
    fn remove_token_observer_0x0051ab70_keeps_the_others() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        let b = observers.legacy(Some("b".into()), "C.D");
        let c = observers.legacy(Some("c".into()), "E.F");
        observers.remove_token_observer("b");
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [a, c]);
        assert_ne!(a, b);
    }

    /// `GuiMovie::RemoveTokenObserver` 0x0051AB70 looks in the label map `AddTokenObserverWithID` 0x0051A4A0 puts a
    /// batch observer in under "_cb" and its id (0x0051A550): that label removes it.
    #[test]
    fn remove_token_observer_0x0051ab70_removes_a_batch_observer_by_its_label() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        observers.remove_token_observer(&tokens::batch_label(5));
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [6]);
    }

    /// `GuiFSCommand::RemoveTokenObserver` 0x0051B570: the movie's fscommand passes its argument as the label
    /// (0x0051B59C) and sets no `fsc_retval`.
    #[test]
    fn remove_token_observer_0x0051ab70_is_the_movies_fscommand() {
        let shared = Rc::new(Shared::default());
        let id = shared.observers.borrow_mut().legacy(Some("a".into()), "A.B");
        shared.observers.borrow_mut().legacy(Some("b".into()), "C.D");
        *shared.retval.borrow_mut() = Some(Value::Number(1.0));
        assert!(Fs(shared.clone()).on_fs_command("RemoveTokenObserver", "a"));
        assert!(shared.observers.borrow().list.iter().all(|o| o.id != id));
        assert_eq!(shared.observers.borrow().list.len(), 1);
        assert_eq!(*shared.retval.borrow(), Some(Value::Number(1.0)));
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: every observer the id map holds is deleted (0x0051927D), a
    /// batch's and `AddTokenObserver`'s alike, so no id is held after.
    #[test]
    fn delete_token_observers_by_id_0x00519230_deletes_every_observer() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 2.0);
        let legacy = observers.legacy(Some("a".into()), "E.F");
        observers.delete_token_observers_by_id();
        assert!(observers.list.is_empty());
        for id in [5, 6, legacy] {
            assert!(observers.list.iter().all(|o| o.id != id));
        }
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: the map is left as a new one is (size 0 at 0x005192A9, its head
    /// linked to itself at 0x005192A3 to 0x005192B6), so an id held before is added again as a new observer, with the
    /// new path and nothing told yet.
    #[test]
    fn delete_token_observers_by_id_0x00519230_leaves_a_map_that_takes_the_ids_again() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        tell(&mut observers.list[0], "x");
        observers.delete_token_observers_by_id();
        observers.add(5, "C.D".into(), 0.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, 5);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: a map holding nothing is left holding nothing (the loop ends at
    /// once, 0x0051925A), and takes an observer after as before.
    #[test]
    fn delete_token_observers_by_id_0x00519230_leaves_an_empty_map_empty() {
        let mut observers = Observers::default();
        observers.delete_token_observers_by_id();
        assert!(observers.list.is_empty());
        observers.delete_token_observers_by_id();
        assert!(observers.list.is_empty());
        observers.add(5, "A.B".into(), 0.0);
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230: only the id map is its own; the count `AddTokenObserver` gives
    /// its ids from is not in it, so the next such observer takes the next id down, not 0x7FFFFFFE again.
    #[test]
    fn delete_token_observers_by_id_0x00519230_leaves_the_count_of_add_token_observer_ids() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        let b = observers.legacy(Some("b".into()), "C.D");
        observers.delete_token_observers_by_id();
        assert_eq!(observers.legacy(Some("a".into()), "E.F"), b - 1);
        assert_eq!(a, 0x7FFF_FFFE);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "E.F");
    }

    /// `GuiMovie::DeleteTokenObserversByID` 0x00519230, then `ProcessRemoveTokenObserverBatch` 0x0051AC10 and
    /// `ProcessAddTokenObserverBatch` 0x0051A8B0: a removal of an id deleted finds nothing, and a batch's triple under
    /// that id adds it anew.
    #[test]
    fn delete_token_observers_by_id_0x00519230_then_the_batches_find_no_id_held() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        observers.delete_token_observers_by_id();
        assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
        assert!(observers.list.is_empty());
        let batch = [Value::Number(6.0), Value::String("E.F".into()), Value::Number(0.0)];
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![6]));
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "E.F");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::Reset` 0x0051A2F0: the label map is emptied (0x0051A35C, 0x0051A376), so a label held before is found
    /// no more: `AddTokenObserver` under it makes a new observer with the new path (a label held would keep its first
    /// path and id), and a batch observer's "_cb" label is gone too.
    #[test]
    fn reset_0x0051a2f0_leaves_no_label_held() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        observers.add(5, "C.D".into(), 0.0);
        observers.reset();
        assert!(observers.list.iter().all(|o| o.label.is_none()));
        let again = observers.legacy(Some("a".into()), "E.F");
        assert_ne!(again, a);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "E.F");
        assert!(observers.list[0].token.is_unread());
        observers.remove_token_observer(&tokens::batch_label(5));
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::Reset` 0x0051A2F0: every observer is deleted and the id map emptied (`DeleteTokenObserversByID`
    /// 0x00519230, 0x0051A38C), a batch's and `AddTokenObserver`'s alike, so an id held before is added again as a new
    /// observer, with the new path and delay and nothing told yet.
    #[test]
    fn reset_0x0051a2f0_leaves_no_id_held() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 2.0);
        tell(&mut observers.list[0], "x");
        let legacy = observers.legacy(Some("a".into()), "E.F");
        observers.reset();
        for id in [5, 6, legacy] {
            assert!(observers.list.iter().all(|o| o.id != id));
        }
        assert!(observers.list.is_empty());
        observers.add(5, "G.H".into(), 3.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, 5);
        assert_eq!(observers.list[0].token.path(), "G.H");
        assert_eq!(observers.list[0].token.delay(), 3.0);
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::Reset` 0x0051A2F0: the count `AddTokenObserver` gives its ids from (+0x98, 0x0051A414) is not written
    /// (the writes are to +0x38, +0x5C and +0x60), so the next such observer takes the next id down, not 0x7FFFFFFE
    /// again.
    #[test]
    fn reset_0x0051a2f0_leaves_the_count_of_add_token_observer_ids() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        let b = observers.legacy(Some("b".into()), "C.D");
        observers.reset();
        assert_eq!(a, 0x7FFF_FFFE);
        assert_eq!(b, 0x7FFF_FFFD);
        assert_eq!(observers.legacy(Some("c".into()), "E.F"), 0x7FFF_FFFC);
    }

    /// `GuiMovie::Reset` 0x0051A2F0: a movie holding no observers is left holding none (the list clear at 0x0051A35C
    /// and the delete loop of 0x0051A38C have nothing to do), twice over, and takes observers after as before.
    #[test]
    fn reset_0x0051a2f0_leaves_an_empty_movie_empty() {
        let mut observers = Observers::default();
        observers.reset();
        assert!(observers.list.is_empty());
        observers.reset();
        assert!(observers.list.is_empty());
        observers.add(5, "A.B".into(), 0.0);
        assert_eq!(observers.legacy(Some("a".into()), "C.D"), 0x7FFF_FFFE);
        assert_eq!(observers.list.len(), 2);
    }

    /// `GuiMovie::Reset` 0x0051A2F0, then `ProcessRemoveTokenObserverBatch` 0x0051AC10 and
    /// `ProcessAddTokenObserverBatch` 0x0051A8B0: a removal of an id reset away finds nothing, and a batch's triple
    /// under that id adds it anew.
    #[test]
    fn reset_0x0051a2f0_then_the_batches_find_nothing_held() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        observers.reset();
        assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
        assert!(observers.list.is_empty());
        let batch = [Value::Number(6.0), Value::String("E.F".into()), Value::Number(0.0)];
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![6]));
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "E.F");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer under the id is dropped from the id map
    /// (0x0051ABF3), so an observer added later under that id is a new one, with the new path and nothing told yet.
    #[test]
    fn remove_token_observer_by_id_0x0051abc0_drops_the_observer_and_frees_its_id() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        tell(&mut observers.list[0], "x");
        observers.remove_token_observer_by_id(5);
        assert!(observers.list.is_empty());
        observers.add(5, "C.D".into(), 0.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: the observer's label is erased too (the label map +0x3C,
    /// 0x0051ABE7): `AddTokenObserver` with that label makes a new observer, with the next id and the new path.
    #[test]
    fn remove_token_observer_by_id_0x0051abc0_frees_the_label() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        observers.remove_token_observer_by_id(a);
        let b = observers.legacy(Some("a".into()), "C.D");
        assert_eq!(b, a - 1);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: only the observer under the id goes; the others keep their
    /// places.
    #[test]
    fn remove_token_observer_by_id_0x0051abc0_keeps_the_others() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        observers.add(7, "E.F".into(), 0.0);
        observers.remove_token_observer_by_id(6);
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [5, 7]);
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0: an id not held (the map's value null, 0x0051ABDB) does nothing.
    #[test]
    fn remove_token_observer_by_id_0x0051abc0_does_nothing_for_an_id_not_held() {
        let mut observers = Observers::default();
        observers.remove_token_observer_by_id(5);
        assert!(observers.list.is_empty());
        observers.add(5, "A.B".into(), 0.0);
        observers.remove_token_observer_by_id(6);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, 5);
    }

    /// `GuiMovie::RemoveTokenObserverByID` 0x0051ABC0 erases the label `AddTokenObserverWithID` 0x0051A4A0 gave a batch
    /// observer (its id and "_cb", 0x0051ABE7): `AddTokenObserver` with that label afterwards finds nothing held and
    /// makes a new observer under its own id.
    #[test]
    fn remove_token_observer_by_id_0x0051abc0_frees_a_batch_observers_label() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.remove_token_observer_by_id(5);
        let id = observers.legacy(Some(tokens::batch_label(5)), "C.D");
        assert_ne!(id, 5);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, id);
        assert_eq!(observers.list[0].token.path(), "C.D");
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: every id of the batch has its observer removed
    /// (0x0051AD3B); the observers whose ids are not in it stay, in their places.
    #[test]
    fn process_remove_token_observer_batch_0x0051ac10_removes_each_id() {
        let mut observers = Observers::default();
        for id in [5, 6, 7, 8] {
            observers.add(id, "A.B".into(), 0.0);
        }
        observers.process_remove_token_observer_batch(&[Value::Number(8.0), Value::Number(6.0)]);
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [5, 7]);
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: an id no observer holds is passed over
    /// (`RemoveTokenObserverByID` 0x0051ABC0 does nothing for it) and the ids after it are still removed.
    #[test]
    fn process_remove_token_observer_batch_0x0051ac10_passes_over_an_id_not_held() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        let batch = [Value::Number(9.0), Value::Number(5.0)];
        assert!(observers.process_remove_token_observer_batch(&batch));
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [6]);
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: a batch with ids is emptied after (its size set to 0,
    /// 0x0051AD6B), so the caller is told to empty it.
    #[test]
    fn process_remove_token_observer_batch_0x0051ac10_empties_a_batch_with_ids() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        assert!(observers.process_remove_token_observer_batch(&[Value::Number(5.0)]));
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10: an empty batch (size 0, 0x0051AC79) does nothing: no
    /// observer is removed and the variable is not written.
    #[test]
    fn process_remove_token_observer_batch_0x0051ac10_leaves_an_empty_batch() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        assert!(!observers.process_remove_token_observer_batch(&[]));
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::ProcessRemoveTokenObserverBatch` 0x0051AC10 removes by id, the batch's own ids
    /// (`AddTokenObserverWithID` 0x0051A4A0): an `AddTokenObserver` observer is removed by the id that call gave back.
    #[test]
    fn process_remove_token_observer_batch_0x0051ac10_removes_a_labelled_observer_by_its_id() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("a".into()), "A.B");
        observers.add(5, "C.D".into(), 0.0);
        observers.process_remove_token_observer_batch(&[Value::Number(a as f64)]);
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [5]);
    }

    /// `GuiMovie::HasTokenObserver` 0x00519340: with no observers held (the map's size 0, 0x00519346) no label is held,
    /// so `AddTokenObserver` makes a new observer.
    #[test]
    fn has_token_observer_0x00519340_holds_no_label_when_empty() {
        let mut observers = Observers::default();
        assert_eq!(observers.legacy(Some("cb".into()), "A.B"), 0x7FFF_FFFE);
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::HasTokenObserver` 0x00519340: a label an observer was added under is held, so `AddTokenObserver`
    /// gives that observer's id back and makes none.
    #[test]
    fn has_token_observer_0x00519340_holds_a_label_added() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("cb".into()), "A.B");
        assert_eq!(observers.legacy(Some("cb".into()), "C.D"), a);
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::HasTokenObserver` 0x00519340: a label nobody was added under is not held, though others are.
    #[test]
    fn has_token_observer_0x00519340_holds_no_other_label() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("cb".into()), "A.B");
        let b = observers.legacy(Some("other".into()), "A.B");
        assert_ne!(a, b);
        assert_eq!(observers.list.len(), 2);
    }

    /// `GuiMovie::HasTokenObserver` 0x00519340: the map's key is a wstring matched exactly, so a label differing only
    /// in letter case is not held.
    #[test]
    fn has_token_observer_0x00519340_matches_case_sensitively() {
        let mut observers = Observers::default();
        let a = observers.legacy(Some("cb".into()), "A.B");
        let b = observers.legacy(Some("CB".into()), "A.B");
        assert_ne!(a, b);
        assert_eq!(observers.list.len(), 2);
    }

    /// `GuiMovie::HasTokenObserver` 0x00519340 looks in the one map `AddTokenObserverWithID` 0x0051A4A0 registers its
    /// observers in, under "_cb" and the id (0x0051A550): that label is held, and `AddTokenObserver` gives the id back.
    #[test]
    fn has_token_observer_0x00519340_holds_a_batch_observers_label() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        assert_eq!(observers.legacy(Some(tokens::batch_label(5)), "C.D"), 5);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "A.B");
    }

    /// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id registered is held (find is not the map's end, 0x00519216),
    /// so `AddTokenObserverWithID` 0x0051A4A0 updates that observer (its new path, its delay kept, told again) and adds
    /// none.
    #[test]
    fn has_token_observer_with_id_0x005191e0_holds_an_id_added() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        tell(&mut observers.list[0], "x");
        observers.add(5, "C.D".into(), 0.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, 5);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert_eq!(observers.list[0].token.delay(), 2.0);
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id never registered is not held (find is the map's end), so
    /// `AddTokenObserverWithID` 0x0051A4A0 registers a new observer under it, with its path and delay, under "_cb" and
    /// the id.
    #[test]
    fn has_token_observer_with_id_0x005191e0_holds_no_id_when_empty() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].id, 5);
        assert_eq!(observers.list[0].token.path(), "A.B");
        assert_eq!(observers.list[0].token.delay(), 2.0);
        assert_eq!(observers.list[0].label, Some(tokens::batch_label(5)));
    }

    /// `GuiMovie::HasTokenObserverWithID` 0x005191E0: an id whose observer was removed (`RemoveTokenObserverByID`
    /// 0x0051ABC0, from `ProcessRemoveTokenObserverBatch` 0x0051AC10) is no longer held, so adding it again makes a new
    /// observer with the new delay.
    #[test]
    fn has_token_observer_with_id_0x005191e0_holds_no_id_removed() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        observers.process_remove_token_observer_batch(&[Value::Number(5.0)]);
        observers.add(5, "C.D".into(), 3.0);
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert_eq!(observers.list[0].token.delay(), 3.0);
    }

    /// `GuiMovie::HasTokenObserverWithID` 0x005191E0: the map's key is the id matched exactly (find 0x007F4F60), so
    /// another id held does not make this one held: both observers stay, each with its own path.
    #[test]
    fn has_token_observer_with_id_0x005191e0_holds_no_other_id() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 0.0);
        let held: Vec<(i64, &str)> = observers.list.iter().map(|o| (o.id, o.token.path())).collect();
        assert_eq!(held, [(5, "A.B"), (6, "C.D")]);
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id not held gets a new observer of the path with the given
    /// delay (0x0051A538), held under the id (0x0051A569) after the observers already there.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_makes_a_new_observer_for_a_new_id() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        observers.add(6, "C.D".into(), 2.0);
        let held: Vec<(i64, &str, f32)> = observers
            .list
            .iter()
            .map(|o| (o.id, o.token.path(), o.token.delay()))
            .collect();
        assert_eq!(held, [(5, "A.B", 0.0), (6, "C.D", 2.0)]);
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: a new observer is put in the label map under "_cb" and the id
    /// (0x0051A550), so `RemoveTokenObserver` 0x0051AB70 finds it by that label.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_labels_a_new_observer_cb_and_its_id() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 0.0);
        assert_eq!(observers.list[0].label, Some(tokens::batch_label(5)));
        observers.remove_token_observer(&tokens::batch_label(5));
        assert!(observers.list.is_empty());
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: the label map's `operator[]` (0x0051A550) overwrites the entry,
    /// so an `AddTokenObserver` observer under the same "_cb" label is no longer found by it: `HasTokenObserver`
    /// 0x00519340 and `RemoveTokenObserver` 0x0051AB70 find the new one, and the old stays held under its own id.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_takes_the_label_over() {
        let mut observers = Observers::default();
        let old = observers.legacy(Some(tokens::batch_label(5)), "A.B");
        assert_ne!(old, 5);
        observers.add(5, "C.D".into(), 0.0);
        assert_eq!(observers.legacy(Some(tokens::batch_label(5)), "E.F"), 5);
        assert_eq!(observers.list.len(), 2);
        observers.remove_token_observer(&tokens::batch_label(5));
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [old]);
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0 alone writes the label map under "_cb" and the id (0x0051A550):
    /// `AddTokenObserver` 0x0051A3C0 writes it under its own label only (0x0051A468), so a new observer of its,
    /// whatever id the count gives it, leaves an observer held under "_cb" and that id's digits found by its label.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_is_the_only_one_to_take_a_cb_label() {
        let mut observers = Observers::default();
        let second = 0x7FFF_FFFD;
        let first = observers.legacy(Some(tokens::batch_label(second)), "A.B");
        assert_eq!(observers.legacy(Some("x".into()), "C.D"), second);
        assert_eq!(observers.legacy(Some(tokens::batch_label(second)), "E.F"), first);
        assert_eq!(observers.list.len(), 2);
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: a new observer is refreshed at once (`Refresh` 0x005C7CE0,
    /// 0x0051A56B): its first value is told without waiting out its delay.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_tells_a_new_observer_at_once() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        assert!(observers.list[0].token.is_unread());
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held makes no observer; it takes the new path (0x0051A59D)
    /// and the delay argument goes unused, so its delay and the time it has waited are kept.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_updates_a_held_ids_path_only() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        observers.add(5, "C.D".into(), 7.0);
        assert_eq!(observers.list.len(), 1);
        let o = &observers.list[0];
        assert_eq!(o.token.path(), "C.D");
        assert_eq!(o.token.delay(), 2.0);
        assert_eq!(o.label, Some(tokens::batch_label(5)));
    }

    /// `GuiMovie::AddTokenObserverWithID` 0x0051A4A0: an id held is refreshed (0x0051A5A4), so its value is told again
    /// though it has not changed, without waiting out its delay.
    #[test]
    fn add_token_observer_with_id_0x0051a4a0_tells_a_held_id_again() {
        let mut observers = Observers::default();
        observers.add(5, "A.B".into(), 2.0);
        tell(&mut observers.list[0], "x");
        observers.add(5, "A.B".into(), 2.0);
        assert!(observers.list[0].token.is_unread());
    }

    /// A batch triple: id, token path, delay.
    fn triple(id: f64, path: &str, delay: f64) -> [Value; 3] {
        [Value::Number(id), Value::String(path.into()), Value::Number(delay)]
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a batch holding no whole triple (size 0, 1 or 2,
    /// 0x0051A934) adds nothing and is not emptied (0x0051A936 jumps past the clear at 0x0051AB33).
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_leaves_a_batch_with_no_whole_triple() {
        let mut observers = Observers::default();
        assert_eq!(observers.process_add_token_observer_batch(&[]), None);
        assert_eq!(observers.process_add_token_observer_batch(&[Value::Number(5.0)]), None);
        let two = [Value::Number(5.0), Value::String("A.B".into())];
        assert_eq!(observers.process_add_token_observer_batch(&two), None);
        assert!(observers.list.is_empty());
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: each whole triple with a string path adds its observer
    /// (`AddTokenObserverWithID` 0x0051A4A0, 0x0051AAE4), in the batch's order.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_adds_each_triple_in_order() {
        let mut observers = Observers::default();
        let batch = [triple(7.0, "A.B", 0.0), triple(5.0, "C.D", 0.0)].concat();
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![7, 5]));
        let held: Vec<(i64, &str)> = observers.list.iter().map(|o| (o.id, o.token.path())).collect();
        assert_eq!(held, [(7, "A.B"), (5, "C.D")]);
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a triple whose path is not a string (type 4, 0x0051AA65) is
    /// passed over, and the triples after it are still read.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_passes_over_a_triple_without_a_string_path() {
        let mut observers = Observers::default();
        let mut batch = vec![Value::Number(5.0), Value::Number(1.0), Value::Number(0.0)];
        batch.extend(triple(6.0, "C.D", 0.0));
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![6]));
        let ids: Vec<i64> = observers.list.iter().map(|o| o.id).collect();
        assert_eq!(ids, [6]);
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: the id is cut toward zero (the FPU's rounding set to chop,
    /// 0x0051AA2F, before FISTP), so 5.7 is 5, not 6.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_cuts_the_id_toward_zero() {
        let mut observers = Observers::default();
        assert_eq!(
            observers.process_add_token_observer_batch(&triple(5.7, "A.B", 0.0)),
            Some(vec![5])
        );
        assert_eq!(observers.list[0].id, 5);
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: the triple's third value is the observer's delay, as a
    /// float (0x0051AAD3).
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_gives_the_delay_as_a_float() {
        let mut observers = Observers::default();
        observers.process_add_token_observer_batch(&triple(5.0, "A.B", 0.1));
        assert_eq!(observers.list[0].token.delay(), 0.1_f32);
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: only whole triples are read (the size divided by 3,
    /// 0x0051A90F to 0x0051A91C): the values left over after the last are not.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_reads_no_part_triple() {
        let mut observers = Observers::default();
        let mut batch = triple(5.0, "A.B", 0.0).to_vec();
        batch.extend([Value::Number(6.0), Value::String("C.D".into())]);
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![5]));
        assert_eq!(observers.list.len(), 1);
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0: a batch with a whole triple is emptied after (0x0051AB33),
    /// even when no triple had a string path.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_empties_a_batch_with_a_whole_triple() {
        let mut observers = Observers::default();
        let batch = [Value::Number(5.0), Value::Undefined, Value::Number(0.0)];
        assert_eq!(observers.process_add_token_observer_batch(&batch), Some(vec![]));
        assert!(observers.list.is_empty());
    }

    /// `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0 hands a held id to `AddTokenObserverWithID` 0x0051A4A0,
    /// which keeps its observer and delay and takes the new path (0x0051A59D): the batch's delay does not replace the
    /// held one.
    #[test]
    fn process_add_token_observer_batch_0x0051a8b0_updates_a_held_id() {
        let mut observers = Observers::default();
        observers.process_add_token_observer_batch(&triple(5.0, "A.B", 2.0));
        assert_eq!(
            observers.process_add_token_observer_batch(&triple(5.0, "C.D", 7.0)),
            Some(vec![5])
        );
        assert_eq!(observers.list.len(), 1);
        assert_eq!(observers.list[0].token.path(), "C.D");
        assert_eq!(observers.list[0].token.delay(), 2.0);
    }

    /// The observer told `text`, as a round leaves it.
    fn tell(observer: &mut Observer, text: &str) {
        let walk = Walk {
            trail: Vec::new(),
            text: Some(text.to_owned()),
        };
        observer.token.update(walk, 0.0);
    }
}

#[cfg(test)]
mod bitmap_tests {
    use super::*;
    use std::io::Write;

    /// Fixture: the stage, as big as the view so that a stage pixel is a view pixel (`view_scale` 1).
    const STAGE: (u32, u32) = (1024, 768);
    /// Fixture: twips a pixel (the SWF format's unit).
    const TWIPS: i64 = 20;
    /// Fixture: the movie's picture, 2 by 2 pixels.
    const PICTURE: u32 = 2;

    /// SWF's bit-packed records, most significant bit first.
    #[derive(Default)]
    struct Bits {
        bytes: Vec<u8>,
        used: u8,
    }

    impl Bits {
        fn put(&mut self, value: i64, n: u32) {
            for i in (0..n).rev() {
                if self.used == 0 {
                    self.bytes.push(0);
                }
                if (value >> i) & 1 == 1 {
                    *self.bytes.last_mut().unwrap() |= 0x80 >> self.used;
                }
                self.used = (self.used + 1) % 8;
            }
        }

        fn done(self) -> Vec<u8> {
            self.bytes
        }
    }

    fn tag(code: u16, body: &[u8]) -> Vec<u8> {
        let mut out = (code << 6 | 0x3F).to_le_bytes().to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    fn rect(bits: &mut Bits, w: i64, h: i64) {
        bits.put(16, 5);
        for v in [0, w, 0, h] {
            bits.put(v, 16);
        }
    }

    /// A movie of `STAGE` whose picture (id 1, `PICTURE` pixels a side, white) is exported as "pic", drawn by a shape
    /// over the whole stage (its fill's matrix stretches the picture's own pixels over it, clipped, not smoothed), with
    /// a clip (id 3) exported as "clip".
    fn movie() -> Vec<u8> {
        let (w, h) = (i64::from(STAGE.0) * TWIPS, i64::from(STAGE.1) * TWIPS);
        let mut swf = Vec::new();
        // DefineBitsLossless (20): 32-bit ARGB, zlib.
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&[0xFF; (PICTURE * PICTURE * 4) as usize]).unwrap();
        let mut bitmap = 1u16.to_le_bytes().to_vec();
        bitmap.push(5);
        bitmap.extend((PICTURE as u16).to_le_bytes());
        bitmap.extend((PICTURE as u16).to_le_bytes());
        bitmap.extend(z.finish().unwrap());
        swf.extend(tag(20, &bitmap));
        // DefineShape (2): a rectangle over the stage filled with the picture.
        let mut shape = 2u16.to_le_bytes().to_vec();
        let mut bits = Bits::default();
        rect(&mut bits, w, h);
        shape.extend(bits.done());
        shape.extend([1, 0x43]); // one fill: clipped bitmap, not smoothed
        shape.extend(1u16.to_le_bytes());
        let mut bits = Bits::default();
        bits.put(1, 1); // HasScale
        bits.put(31, 5);
        bits.put((w / i64::from(PICTURE)) << 16, 31);
        bits.put((h / i64::from(PICTURE)) << 16, 31);
        bits.put(0, 1); // no rotation
        bits.put(0, 5); // no translation
        shape.extend(bits.done());
        shape.push(0); // no line styles
        let mut bits = Bits::default();
        bits.put(1, 4); // fill bits
        bits.put(0, 4); // line bits
        bits.put(0b000101, 6); // style change: fill style 1, move to
        bits.put(2, 5);
        bits.put(0, 2);
        bits.put(0, 2);
        bits.put(1, 1);
        for (dx, dy) in [(w, 0), (0, h), (-w, 0), (0, -h)] {
            bits.put(0b11, 2); // an edge, straight
            bits.put(14, 4); // 16 bits
            bits.put(0, 1); // vertical or horizontal
            bits.put(i64::from(dx == 0), 1);
            bits.put(if dx == 0 { dy } else { dx }, 16);
        }
        bits.put(0, 6); // end
        shape.extend(bits.done());
        swf.extend(tag(2, &shape));
        // DefineSprite (39): an empty clip.
        let mut sprite = 3u16.to_le_bytes().to_vec();
        sprite.extend(1u16.to_le_bytes());
        sprite.extend(tag(1, &[]));
        sprite.extend(tag(0, &[]));
        swf.extend(tag(39, &sprite));
        // ExportAssets (56).
        let mut exports = 2u16.to_le_bytes().to_vec();
        exports.extend(1u16.to_le_bytes());
        exports.extend(b"pic\0");
        exports.extend(3u16.to_le_bytes());
        exports.extend(b"clip\0");
        swf.extend(tag(56, &exports));
        // PlaceObject2 (26): the shape at depth 1.
        let mut place = vec![0x02];
        place.extend(1u16.to_le_bytes());
        place.extend(2u16.to_le_bytes());
        swf.extend(tag(26, &place));
        swf.extend(tag(1, &[]));
        swf.extend(tag(0, &[]));
        let mut bits = Bits::default();
        rect(&mut bits, w, h);
        let mut out = b"FWS\x08\0\0\0\0".to_vec();
        out.extend(bits.done());
        out.extend_from_slice(&[0, 30, 1, 0]);
        out.extend(swf);
        let len = out.len() as u32;
        out[4..8].copy_from_slice(&len.to_le_bytes());
        out
    }

    /// Windows' software adapter (WARP), so that no GPU is needed.
    fn device() -> Device {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .expect("a software adapter");
        let (device, queue) = futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("a device");
        Device {
            instance,
            adapter,
            device,
            queue,
        }
    }

    /// The movie, loaded and its first frame run, not drawn.
    fn gui(device: &Device) -> Gui {
        let mut g = Gui::on_device(
            device.clone(),
            &movie(),
            "test",
            STAGE,
            Box::new(|_| None),
            None,
            &[],
            (Layers::default(), 0),
        )
        .unwrap();
        g.tick(0.0);
        assert!(g.is_ready());
        g
    }

    /// A texture `width` by 1 whose left half is red and right half blue.
    fn halves(device: &Device, width: u32) -> wgpu::Texture {
        let size = wgpu::Extent3d {
            width,
            height: 1,
            depth_or_array_layers: 1,
        };
        let texture = device.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pixels: Vec<u8> = (0..width)
            .flat_map(|x| {
                if x < width / 2 {
                    [0xFF, 0, 0, 0xFF]
                } else {
                    [0, 0, 0xFF, 0xFF]
                }
            })
            .collect();
        device.queue.write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            size,
        );
        texture
    }

    /// The movie's picture drawn, read back: its pixel at `(x, y)`, RGBA.
    fn drawn(device: &Device, g: &mut Gui, (x, y): (u32, u32)) -> [u8; 4] {
        g.render();
        let texture = g.texture().unwrap();
        let row = texture.width() * 4;
        let buffer = device.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * texture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        device.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = buffer.slice(..).get_mapped_range().unwrap();
        let at = (y * row + x * 4) as usize;
        [data[at], data[at + 1], data[at + 2], data[at + 3]]
    }

    /// Ruffle keeps a clip's place in whole twips in an `i32` (`swf::Twips`, 20 a pixel): the farthest pixel it holds.
    const TWIPS_REACH: f64 = i32::MAX as f64 / TWIPS as f64;

    /// The movie with a script's view of it: its first frame run on a renderer that draws nothing, so no device is needed.
    fn headless() -> Gui {
        let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
            width: STAGE.0,
            height: STAGE.1,
            scale_factor: view_scale(STAGE),
        });
        let mut g = Gui::new(
            Box::new(renderer),
            &movie(),
            "test",
            STAGE,
            Box::new(|_| None),
            None,
            &[],
        )
        .unwrap();
        g.tick(0.0);
        g
    }

    /// #587: a clip placed past what Ruffle's twips hold (an engine's place far off the stage, or a script's infinity:
    /// the game's Scaleform keeps places as floats and takes either) still gives its `_width` to a script, as the movies'
    /// layouts read it straight after a place (FloatyLayer's `SetFloatyPosition`), and is stepped and drawn. Ruffle wraps
    /// its place into the bounds (`Matrix * Rectangle`) and took the width with a checked subtraction, which ended a debug
    /// build (`twips.rs:187: attempt to subtract with overflow`); its release build wraps there too.
    #[test]
    fn a_clip_placed_past_the_twips_reach_gives_its_width() {
        for x in [TWIPS_REACH * 2.0, f64::INFINITY, f64::NEG_INFINITY] {
            let mut g = headless();
            g.set_variable("_root._x", Value::Number(x));
            g.tick(0.0);
            g.render();
            assert!(matches!(g.get_variable("_root._width"), Value::Number(_)), "x {x}");
        }
    }

    /// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: a movie with an image under the name is given the target, which
    /// its shapes then draw in the picture's place.
    #[test]
    #[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
    fn bind_render_target_image_0x0051a5d0_binds_an_image_under_the_name() {
        let device = device();
        let mut g = gui(&device);
        assert!(g.bind_bitmap("pic", halves(&device, PICTURE)));
        assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF, 0, 0, 0xFF]);
    }

    /// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: no resource under the name (the lookup at 0x0051A673 gives none,
    /// 0x0051A6A6) gives the empty handle; the movie draws its own picture as before.
    #[test]
    #[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
    fn bind_render_target_image_0x0051a5d0_binds_nothing_without_the_name() {
        let device = device();
        let mut g = gui(&device);
        assert!(!g.bind_bitmap("none", halves(&device, PICTURE)));
        assert_eq!(drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2)), [0xFF; 4]);
    }

    /// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: a resource under the name that is not an image (its type's high
    /// byte not 1, 0x0051A6BA) gives the empty handle.
    #[test]
    #[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
    fn bind_render_target_image_0x0051a5d0_binds_no_resource_but_an_image() {
        let device = device();
        let mut g = gui(&device);
        assert!(!g.bind_bitmap("clip", halves(&device, PICTURE)));
    }

    /// `GuiMovie::BindRenderTargetImage` 0x0051A5D0: the target is given the image at the picture's own size
    /// (`GImageInfo::SetTexture` 0x0090D440 with the image info's width and height, 0x0051A838-0x0051A848), so a target
    /// of another size is stretched over the picture: one twice as wide shows its right half over the picture's right
    /// half.
    #[test]
    #[ignore = "needs a graphics device: a software one made beside the other tests crashed the test binary"]
    fn bind_render_target_image_0x0051a5d0_stretches_the_target_over_the_picture() {
        let device = device();
        let mut g = gui(&device);
        assert!(g.bind_bitmap("pic", halves(&device, PICTURE * 2)));
        let left = drawn(&device, &mut g, (STAGE.0 / 4, STAGE.1 / 2));
        let right = drawn(&device, &mut g, (STAGE.0 * 3 / 4, STAGE.1 / 2));
        assert_eq!((left, right), ([0xFF, 0, 0, 0xFF], [0, 0, 0xFF, 0xFF]));
    }
}

#[cfg(test)]
mod hit_tests {
    use super::*;

    /// An empty movie whose own frame is `w` by `h` pixels: the header, the frame rectangle (16 bits a field), a
    /// ShowFrame and the End.
    fn empty_swf(w: u32, h: u32) -> Vec<u8> {
        const BITS: u32 = 16;
        const TWIPS: u32 = 20;
        let mut bits: Vec<bool> = (0..5).rev().map(|i| BITS >> i & 1 == 1).collect();
        for v in [0, w * TWIPS, 0, h * TWIPS] {
            bits.extend((0..BITS).rev().map(|i| v >> i & 1 == 1));
        }
        let mut swf = b"FWS\x08\0\0\0\0".to_vec();
        swf.extend(bits.chunks(8).map(|c| {
            c.iter()
                .enumerate()
                .fold(0u8, |b, (i, &on)| b | u8::from(on) << (7 - i))
        }));
        swf.extend_from_slice(&[0, 30, 1, 0]); // 30 frames a second, one frame
        swf.extend_from_slice(&[0x40, 0x00, 0, 0]); // ShowFrame (1), End (0)
        let len = swf.len() as u32;
        swf[4..8].copy_from_slice(&len.to_le_bytes());
        swf
    }

    fn gui(own: (u32, u32), view: (u32, u32)) -> Gui {
        let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
            width: view.0,
            height: view.1,
            scale_factor: view_scale(view),
        });
        Gui::new(
            Box::new(renderer),
            &empty_swf(own.0, own.1),
            "test",
            view,
            Box::new(|_| None),
            None,
            &[],
        )
        .unwrap()
    }

    /// The hit test's point is the viewport's mapped through the view (`GFxMovieRoot::HitTest` 0x00950870), as a mouse
    /// event's is: a 1024 by 768 movie in a 1920 by 1200 view is centred, so the viewport's (448, 216) is the stage's
    /// corner and the tutorial box's arrow at (1891, 905) is the stage's (1443, 689) (#447: the raw point missed every
    /// movie's shapes).
    #[test]
    fn a_viewport_point_is_the_centred_stage_point() {
        let mut g = gui((1024, 768), (1920, 1200));
        assert_eq!(g.viewport_to_stage(448.0, 216.0), (0.0, 0.0));
        assert_eq!(g.viewport_to_stage(1891.0, 905.0), (1443.0, 689.0));
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: a new view's background alpha is set to 0 (slot 0x84 given 0.0,
    /// 0x00514A91), so only what the movie draws shows over the game, not its stage colour.
    #[test]
    fn create_movie_view_0x00514940_makes_the_background_transparent() {
        let mut g = gui((1024, 768), (1280, 1024));
        let alpha = g.with_player(|p| p.background_color().map(|c| c.a));
        assert_eq!(alpha, Some(0));
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: the view is made with its first frame not run (the definition's
    /// slot 0x44 given 0, 0x00514A57); the first frame runs at the first advance.
    #[test]
    fn create_movie_view_0x00514940_runs_no_frame_at_creation() {
        let mut g = gui((1024, 768), (1280, 1024));
        assert!(!g.is_ready(), "nothing run as the view is made");
        g.tick(0.0);
        assert!(g.is_ready(), "the first advance runs the first frame");
    }

    /// `GFxMovieRoot::SetVariable` 0x0095A3B0 sets a variable on a clip that resolves: `_root.Filename`, the engine's
    /// record name every movie is given at its start, takes (a clip reads as null through the external interface, and
    /// every set on a clip's variable was refused as unresolved); a path under no clip does not.
    #[test]
    fn set_variable_0x0095a3b0_takes_on_the_root_clip() {
        let mut g = gui((1024, 768), (1280, 1024));
        g.tick(0.0);
        assert!(g.resolves("_root"));
        assert!(g.set_variable_took("_root.Filename", Value::String("navbar".into())));
        assert_eq!(g.get_variable("_root.Filename"), Value::String("navbar".into()));
        assert!(!g.resolves("_root.NoSuchClip"));
        assert!(!g.set_variable_took("_root.NoSuchClip._visible", Value::Bool(false)));
    }

    /// Under 1024 by 768 the view's scale makes the stage 1024 by 768 (`view_scale`): the viewport's middle is the
    /// stage's.
    #[test]
    fn a_small_view_scales_its_point() {
        let mut g = gui((1024, 768), (800, 600));
        assert_eq!(g.viewport_to_stage(400.0, 300.0), (512.0, 384.0));
        assert_eq!(g.viewport_to_stage(0.0, 0.0), (0.0, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The factor Ruffle is given for the engine's scale `s` (the viewport's Scale divides what is drawn).
    fn factor_of(s: f64) -> f64 {
        1.0 / s
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// `ResizeView` 0x005111B0: at 1024 by 768 and over (0x00511252-0x00511260) the scale stays 1.
    #[test]
    fn resize_view_0x005111b0_keeps_scale_one_from_1024_by_768_up() {
        assert_eq!(view_scale((1024, 768)), 1.0);
        assert_eq!(view_scale((1920, 1080)), 1.0);
        assert_eq!(view_scale((1280, 1024)), 1.0);
    }

    /// `ResizeView` 0x005111B0: under 1024 by 768 with width / height at most 4/3, the scale is 1024 / width
    /// (0x005112A5), 4/3 itself included (the jump at 0x00511297 is taken on equal).
    #[test]
    fn resize_view_0x005111b0_scales_a_narrow_small_view_by_its_width() {
        assert!(close(view_scale((800, 600)), factor_of(1024.0 / 800.0)));
        assert!(close(view_scale((640, 600)), factor_of(1024.0 / 640.0)));
        assert!(close(view_scale((1000, 900)), factor_of(1024.0 / 1000.0)));
        // Tall enough but too narrow: still worked from the width.
        assert!(close(view_scale((800, 900)), factor_of(1024.0 / 800.0)));
    }

    /// `ResizeView` 0x005111B0: under 1024 by 768 with width / height over 4/3, the scale is 768 / height (0x0051129B).
    #[test]
    fn resize_view_0x005111b0_scales_a_wide_small_view_by_its_height() {
        // Seen in the game at 1280 by 720: drawn at 0.9375.
        assert!(close(view_scale((1280, 720)), 0.9375));
        assert!(close(view_scale((1024, 700)), factor_of(768.0 / 700.0)));
        assert!(close(view_scale((900, 600)), factor_of(768.0 / 600.0)));
    }

    /// `ResizeView` 0x005111B0 works the scale from the view's rectangle, the pillarbox's when there is one: a 16:9
    /// rectangle 1066 by 600 is wider than 4/3 and is worked from its height, where its 1200 by 600 window would be
    /// too.
    #[test]
    fn resize_view_0x005111b0_works_a_pillarboxed_view_from_its_own_size() {
        assert!(close(view_scale((1066, 600)), factor_of(768.0 / 600.0)));
        // A rectangle 1365 by 768 is no smaller than 1024 by 768: scale 1.
        assert_eq!(view_scale((1365, 768)), 1.0);
    }
}
