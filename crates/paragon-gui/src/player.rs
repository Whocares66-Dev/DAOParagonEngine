//! Ruffle playing one of the game's movies (issue #19): the navigator that gives it other movies from the install, the
//! engine's side of `fscommand` and `ExternalInterface`, and the pointer.

use crate::bridge::{self, Init};
use crate::layers::{Layers, MovieTarget};
use ruffle_core::backend::log::LogBackend;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullExecutor, NullSpawner, OwnedFuture, Request, SuccessResponse,
};
use ruffle_core::backend::ui::FontDefinition;
use ruffle_core::events::{
    KeyDescriptor, KeyLocation, LogicalKey, MouseButton, NamedKey, PhysicalKey, TextControlCode,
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
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use url::{ParseError, Url};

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

/// Ruffle's descriptors of a device (its shaders, bind group layouts, samplers and its pipelines by target format), made
/// once and shared by the movies drawn on it, as its backends are made to share them (an `Arc`): each movie made its own,
/// the shaders compiled again for each (issue #93). Made again for another device.
fn descriptors(device: Device) -> Arc<Descriptors> {
    static MADE: Mutex<Option<(wgpu::Device, Arc<Descriptors>)>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((on, descriptors)) = &*made
        && *on == device.device
    {
        return descriptors.clone();
    }
    let _phase = daolib_sys::profile::phase("gui Descriptors::new");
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

/// The keys that edit or move in a text field.
#[derive(Clone, Copy, Debug)]
pub enum Control {
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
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
    /// A new observer, or an old one's token changed (it keeps its place).
    /// `AddTokenObserver` (0x0051A3C0, DAOLib dev/GUI.md): a label already held gives its observer's id back and keeps the first
    /// path, the movie then storing the new callback under that id so that the earlier one goes quiet; it is resolved again, so a
    /// value is delivered at once (inferred: that the re-resolve delivers). Else a new observer, its id counting down from
    /// 0x7FFFFFFE (0x0051A109, 0x0051A414).
    fn legacy(&mut self, label: Option<String>, path: &str) -> i64 {
        if let Some(label) = &label
            && let Some(held) = self.list.iter_mut().find(|o| o.label.as_ref() == Some(label))
        {
            held.last = None;
            return held.id;
        }
        self.next_legacy += 1;
        let id = 0x7FFF_FFFF - self.next_legacy;
        self.add(id, path.to_owned(), 0.0);
        if let Some(o) = self.list.iter_mut().find(|o| o.id == id) {
            o.label = label;
        }
        id
    }

    fn add(&mut self, id: i64, path: String, delay: f32) {
        let observer = Observer {
            id,
            label: None,
            path,
            last: None,
            delay,
            waited: 0.0,
        };
        match self.list.iter_mut().find(|o| o.id == id) {
            Some(entry) => *entry = observer,
            None => self.list.push(observer),
        }
    }
}

/// A token observer (`SmartData::TokenStringObserver`): its id, its path, the value last sent, its delay and the time it has
/// waited.
struct Observer {
    id: i64,
    /// The label `AddTokenObserver` was given: the engine keys these observers by it (`ScaleformManager` +0x3C).
    label: Option<String>,
    path: String,
    last: Option<String>,
    delay: f32,
    waited: f32,
}

impl Observer {
    /// The tick of an observer with a change waiting (`TokenStringObserver::Update` 0x005C7CF0, read in Ghidra): no delay, told at
    /// once; else the time adds to +0x40 until it reaches the delay (+0x3C), when it goes back to 0 and the observer is told. The
    /// first answer (RegisterObserver's refresh) never waits.
    fn due(&mut self, dt: f32) -> bool {
        if self.delay <= 0.0 || self.last.is_none() {
            return true;
        }
        self.waited += dt;
        if self.delay > self.waited {
            return false;
        }
        self.waited = 0.0;
        true
    }
}

/// What the token observers keep (`TokenManager.AddTokenObserverBatchData`).
#[derive(Default)]
struct Observers {
    /// In the order they were registered: a later one is told later in a batch (the quickbar's expansion is told after its
    /// screen width, and so ends as the game leaves it).
    list: Vec<Observer>,
    /// How many observers `ExternalInterface.call("AddTokenObserver")` has added, whose ids the engine counts down from 0x7FFFFFFE.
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

/// An empty or blank string, marked with a leading character 1 (the bridge takes it off): Ruffle hands a movie of SWF 8 or
/// below the string "null" for it, which is Flash Player's, not the engine's.
fn marked(value: Value) -> Value {
    match value {
        Value::String(s) if s.trim().is_empty() => Value::String(format!("{}{s}", char::from(1))),
        other => other,
    }
}

struct External(Rc<Shared>);

impl ExternalInterfaceProvider for External {
    fn call_method(&self, _context: &mut ruffle_core::context::UpdateContext<'_>, name: &str, args: &[Value]) -> Value {
        if std::env::var_os("PARAGON_GUI_DEBUG").is_some() && !name.starts_with("dao") {
            eprintln!("gui external {name} {args:?}");
        }
        // The bridge's own question: the last fscommand's answer.
        if name == bridge::RETVAL {
            return marked(self.0.retval.borrow_mut().take().unwrap_or(Value::Null));
        }
        if name == bridge::RETVAL2 {
            return marked(self.0.retval2.borrow_mut().take().unwrap_or(Value::Null));
        }
        // The old way to observe: the engine answers an id (its own count down from 0xFFFFFFFF, a movie's up from 0, and
        // the port's from 0x40000000) and delivers through the same batch.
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
        if std::env::var_os("PARAGON_GUI_DEBUG").is_some() {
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
}

impl Drop for Gui {
    /// The actions the movie has queued (a call's from the engine that has not been ticked since, such as character
    /// creation's FinishSceneFromGame) run while the player can still be reached: Ruffle's own drop of the player runs
    /// them in its last update, where a script that loads a clip (MovieClipLoader.loadClip) asks for the player's handle and
    /// panics, the player being gone (#193: a clip event's handler, queued by the last update, loading a clip as the
    /// movie was closed). What that update queues after its actions (the clip and button events of its mouse step) is
    /// dropped unrun, so the player's own drop has nothing of the movie's to run.
    fn drop(&mut self) {
        if let Ok(mut player) = self.player.lock() {
            player.update(|_| ());
            player.mutate_with_update_context(|context| while context.action_queue.pop_action().is_some() {});
        }
    }
}

/// The scale the engine gives a movie's view, as Ruffle's `scale_factor` (stage = viewport / factor, drawn at the factor):
/// 1 from 1024 by 768 up, and on a smaller view the one that makes the stage at least 1024 by 768, the interface drawn
/// smaller. `FUN_005111B0` (GOG; address library ID 6589, unnamed), run when a view is made and on each resize, sets
/// NoScale (view slot 0x58, 0) and a viewport (slot 0x50) over the window carrying a scale s: with the width under 1024
/// or the height under 768, 1024 / width when width / height <= 4/3 (the float at 0x00BF6154), else 768 / height;
/// otherwise 1. The viewport's scale divides what is drawn: seen in the game at 1280 by 720 (s = 1.0667), the
/// inventory's book 878 pixels wide against 938 at 1280 by 800, 0.9375 = 1 / s. So the factor is 1 / s. The viewport's
/// AspectRatio, the display's pixel aspect (`[0x184]` of the driver manager), is 1 in a window: inferred for a full
/// screen.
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
            // The engine's: the view is the window, NoScale, centred (SetViewScaleMode(0), SetViewAlignment(0)), at `view_scale`; the
            // movies lay themselves out against Stage.width and Stage.height.
            .with_scale_mode(StageScaleMode::NoScale, true)
            .with_align(StageAlign::empty(), true)
            .with_movie(movie)
            .with_autoplay(true)
            .with_quality(quality())
            .build();
        if std::env::var_os("PARAGON_GUI_DEBUG").is_some() {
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
        })
    }

    /// Plays `swf` on `device`, `size` pixels: into a texture of its own (`texture`), or over the game's frame with the
    /// other movies while `layers` says so, in `place` among them.
    #[expect(clippy::too_many_arguments)]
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
            let _phase = daolib_sys::profile::phase("gui WgpuRenderBackend::new");
            WgpuRenderBackend::new(descriptors, target).map_err(|e| e.to_string())?
        };
        let _phase = daolib_sys::profile::phase("gui Gui::new");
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

    /// Gives the movie's picture exported as `name` the texture `texture` (Rgba8Unorm, on the movie's device) in place of
    /// its own, as the engine gives a movie's image resource a render target of its own (0x0051A5D0): the movie's shapes
    /// draw whatever is drawn into the texture, stretched over the picture's own size. Once the movie is loaded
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

    /// While the movies are drawn over the frame: the last frame was drawn to be replayed each frame (its blend modes act on
    /// the scene), so it must be drawn again for each.
    pub fn replays(&mut self) -> bool {
        self.with_backend(|b| b.target().replays()).unwrap_or(false)
    }

    /// While the movies are drawn over the frame: the movie's kept picture is laid over this frame (layers.rs), drawn again
    /// or not. False when the last frame was not drawn to be kept.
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
        let mut player = self.player.lock().unwrap();
        player.set_mouse_in_stage(true);
        player.handle_event(PlayerEvent::MouseMove { x, y });
    }

    /// A button (0 left, 1 right, 2 middle, as the engine numbers them) pressed or released.
    pub fn mouse_button(&mut self, x: f64, y: f64, button: u8, down: bool) -> bool {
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
        self.player.lock().unwrap().handle_event(PlayerEvent::MouseWheel {
            delta: ruffle_core::events::MouseWheelDelta::Lines(notches),
        });
    }

    /// The engine's mouse event to the movie's `Mouse` listeners (`GFxMovieView::HandleEvent`'s down and up): `kind` is
    /// `onMouseDown` or `onMouseUp`, `button` 0 left, 1 right, 2 middle, +4 for a double click. The movies' listeners
    /// (`GUI.Element`'s) turn right and middle presses into `onPress(button)` on the topmost entity.
    pub fn mouse_event(&mut self, kind: &str, button: u8) {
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

    /// The path of the topmost entity under the mouse (`Mouse.getTopMostEntity`), any clip with `all`, else one that takes
    /// the mouse; empty for none.
    pub fn top_entity(&mut self, all: bool) -> String {
        match self.call_bridge(bridge::TARGET, vec![Value::Bool(all)]) {
            Value::String(s) => s,
            _ => String::new(),
        }
    }

    /// A key that edits or moves in a text field, and the key itself for a script that reads `Key.getCode()` (Enter ends
    /// the popups' text entry).
    pub fn control(&mut self, key: Control, down: bool) {
        let (physical, named, text) = match key {
            Control::Enter => (PhysicalKey::Enter, NamedKey::Enter, TextControlCode::Enter),
            Control::Backspace => (PhysicalKey::Backspace, NamedKey::Backspace, TextControlCode::Backspace),
            Control::Delete => (PhysicalKey::Delete, NamedKey::Delete, TextControlCode::Delete),
            Control::Left => (PhysicalKey::ArrowLeft, NamedKey::ArrowLeft, TextControlCode::MoveLeft),
            Control::Right => (
                PhysicalKey::ArrowRight,
                NamedKey::ArrowRight,
                TextControlCode::MoveRight,
            ),
        };
        let key = KeyDescriptor {
            physical_key: physical,
            logical_key: LogicalKey::Named(named),
            key_location: KeyLocation::Standard,
        };
        let mut player = self.player.lock().unwrap();
        if down {
            player.handle_event(PlayerEvent::KeyDown { key });
            player.handle_event(PlayerEvent::TextControl { code: text });
        } else {
            player.handle_event(PlayerEvent::KeyUp { key });
        }
    }

    /// A typed character, for the movie's text fields.
    pub fn text_input(&mut self, c: char) {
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
    /// `TokenManager.PerformBatchTokenReplacements()` is invoked. `value` is the data tree: a path's text, none for a
    /// path that is not there (the movie then gets an empty string). `dt` is the frame's seconds, which an observer with a
    /// delay waits out. Returns how many values were delivered.
    ///
    /// The movie's side of the engine's: `GuiMovie::ProcessAddTokenObserverBatch` 0x0051A8B0 and `ProcessRemoveTokenObserverBatch`
    /// 0x0051AC10 read `TokenManager.AddTokenObserverBatchData` and `RemoveTokenObserverBatchData` (triples of id, path, delay;
    /// ids); `AddTokenObserverWithID` 0x0051A4A0 makes or updates the observer under the id (`HasTokenObserverWithID` 0x005191E0),
    /// `RemoveTokenObserver` 0x0051AB70 and `RemoveTokenObserverByID` 0x0051ABC0 drop one, `QueueTokenValue` 0x00519AA0 keeps
    /// the pending ids and values (a later value of a pending id overwrites it), and `DeliverTokens` 0x00519B00 sets
    /// `TokenManager.BatchTokenReplacementCallbackIDs` and `BatchTokenReplacementValues` and invokes
    /// `TokenManager.PerformBatchTokenReplacements`. `GuiMovie::Reset` 0x0051A2F0 drops them all (`DeleteTokenObserversByID`
    /// 0x00519230); here a closed screen's player, with its observers, is dropped. `HasTokenObserver` 0x00519340 is the label
    /// lookup `legacy` makes.
    pub fn pump_tokens(&mut self, dt: f32, value: &mut dyn FnMut(&str) -> Option<String>) -> usize {
        let numbers = |v: Value| match v {
            Value::List(items) => items,
            _ => Vec::new(),
        };
        let removed = numbers(self.get_variable("TokenManager.RemoveTokenObserverBatchData"));
        let added = numbers(self.get_variable("TokenManager.AddTokenObserverBatchData"));
        if !removed.is_empty() {
            self.set_variable("TokenManager.RemoveTokenObserverBatchData", Value::List(Vec::new()));
        }
        if !added.is_empty() {
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
        }
        let mut delivered = 0;
        for _round in 0..11 {
            let (mut ids, mut values) = (Vec::new(), Vec::new());
            {
                let mut observers = self.shared.observers.borrow_mut();
                if _round == 0 {
                    for id in removed.iter().filter_map(|v| {
                        if let Value::Number(n) = v {
                            Some(*n as i64)
                        } else {
                            None
                        }
                    }) {
                        observers.list.retain(|o| o.id != id);
                    }
                    for triple in added.chunks(3) {
                        if let [Value::Number(id), Value::String(path), delay] = triple {
                            self.shared.traces.borrow_mut().push(format!("observe {id} {path}"));
                            observers.add(*id as i64, path.clone(), delay_of(delay));
                        }
                    }
                }
                for observer in &mut observers.list {
                    // Told once as it is (a path that is not there as an empty string: the portraits of members that
                    // are not there hide on it), and again when it changes.
                    // A token that is there and blank is the engine's empty string (its string attributes are made empty, as
                    // GameModeCutscene's `SubtitleText` ECString is, 0x006928A0), which Ruffle would make "null": it is
                    // marked, and the bridge's daoSet takes the mark off the batch's values. ("null" showed as a blank key,
                    // as the party picker's tooltip name, #147, kept the tutorial box faded, #162, and was a cutscene's
                    // subtitle in the letterbox, #170.)
                    let now = match value(&observer.path) {
                        Some(text) if text.trim().is_empty() => format!("{}{text}", char::from(1)),
                        Some(text) => text,
                        None => String::new(),
                    };
                    // (The frame's time counts once, in its first round.)
                    if observer.last.as_ref() != Some(&now) && observer.due(if _round == 0 { dt } else { 0.0 }) {
                        observer.last = Some(now.clone());
                        ids.push(Value::Number(observer.id as f64));
                        values.push(Value::String(now));
                    }
                }
            }
            if ids.is_empty() {
                break;
            }
            delivered += ids.len();
            self.set_variable("TokenManager.BatchTokenReplacementCallbackIDs", Value::List(ids));
            self.set_variable("TokenManager.BatchTokenReplacementValues", Value::List(values));
            self.invoke("TokenManager", "PerformBatchTokenReplacements", &[]);
            // A movie's callbacks may add observers: they are read the next round (the engine's up to 11 a frame).
            let more = numbers(self.get_variable("TokenManager.AddTokenObserverBatchData"));
            if more.is_empty() {
                break;
            }
            self.set_variable("TokenManager.AddTokenObserverBatchData", Value::List(Vec::new()));
            let mut observers = self.shared.observers.borrow_mut();
            for triple in more.chunks(3) {
                if let [Value::Number(id), Value::String(path), delay] = triple {
                    observers.add(*id as i64, path.clone(), delay_of(delay));
                }
            }
        }
        delivered
    }

    /// The engine setting a variable in the movie (`GFxMovieView::SetVariable`), by its path (`_root.a.b`).
    pub fn set_variable(&mut self, path: &str, value: Value) {
        self.call_bridge(bridge::SET, vec![Value::String(path.into()), value]);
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

/// The stage quality the movies are drawn at: 16x16 (as many samples as the adapter gives the texture, 8 here), PARAGON_GUI_QUALITY
/// (low, medium, high, best, 8x8, 16x16) for comparing. Ruffle draws text as shapes, smoothed only by multisampling, where the
/// game's Scaleform drew it from smoothed glyph textures; at Ruffle's default (high, 4 samples) the menus' text was visibly
/// coarser than the game's at the same size, at 16x16 it is close (the user, 2026-10-21: "The font seems pixelated").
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
        assert_eq!(observers.list[0].path, "A.B");
        // No label: always a new one.
        assert_ne!(observers.legacy(None, "A.B"), observers.legacy(None, "A.B"));
    }

    fn observer(delay: f32, last: Option<&str>) -> Observer {
        Observer {
            label: None,
            id: 1,
            path: "A.B".into(),
            last: last.map(str::to_owned),
            delay,
            waited: 0.0,
        }
    }

    /// `TokenStringObserver::Update` (0x005C7CF0): no delay, at once; a delay waits its time out, told at the frame that reaches it,
    /// and starts again from nothing; the first answer never waits.
    #[test]
    fn a_delayed_observer_waits_its_time_out() {
        assert!(observer(0.0, Some("x")).due(0.0));
        assert!(observer(1.0, None).due(0.0));
        let mut o = observer(1.0, Some("x"));
        assert!(!o.due(0.6));
        assert!(o.due(0.6));
        assert_eq!(o.waited, 0.0);
        assert!(!o.due(0.6));
    }
}
