//! Ruffle playing one of the game's movies (issue #19): the navigator that gives it other movies from the install, the
//! engine's side of `fscommand` and `ExternalInterface`, and the pointer.

use crate::bridge::{self, Init};
use ruffle_core::backend::log::LogBackend;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullExecutor, NullSpawner, OwnedFuture, Request, SuccessResponse,
};
use ruffle_core::backend::ui::FontDefinition;
use ruffle_core::events::MouseButton;
use ruffle_core::external::{ExternalInterfaceProvider, FsCommandProvider, Value};
use ruffle_core::font::FontFileData;
use ruffle_core::indexmap::IndexMap;
use ruffle_core::loader::Error as LoadError;
use ruffle_core::tag_utils::SwfMovieData;
use ruffle_core::{Player, PlayerBuilder, PlayerEvent, StageAlign, StageScaleMode, ViewportDimensions};
use ruffle_render::backend::RenderBackend;
use ruffle_render_wgpu::backend::WgpuRenderBackend;
use ruffle_render_wgpu::descriptors::Descriptors;
use ruffle_render_wgpu::target::TextureTarget;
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

/// What the engine does when a movie calls it: `fscommand(name, args)`, or `ExternalInterface.call(name, ...)`.
pub trait Host {
    /// An `fscommand`. The answer is what the game puts in `_root.fsc_retval` (a number, a string or an array) for the
    /// script to read right after; none leaves what the script set there itself.
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Value>;
    /// An `ExternalInterface.call`, answered with the value it returns.
    fn external(&mut self, name: &str, args: &[Value]) -> Value;
}

/// The movie's other files by name (`gfxfontlib.swf`), as SWF.
pub type Files = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

#[derive(Default)]
struct Shared {
    host: RefCell<Option<Box<dyn Host>>>,
    /// The answer to the last fscommand, read back by the script through `_root.fsc_retval` (see `bridge`).
    retval: RefCell<Option<Value>>,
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
        *self.0.retval.borrow_mut() = answer;
        true
    }
}

struct External(Rc<Shared>);

impl ExternalInterfaceProvider for External {
    fn call_method(&self, _context: &mut ruffle_core::context::UpdateContext<'_>, name: &str, args: &[Value]) -> Value {
        // The bridge's own question: the last fscommand's answer.
        if name == bridge::RETVAL {
            return self.0.retval.borrow_mut().take().unwrap_or(Value::Null);
        }
        match self.0.host.borrow_mut().as_mut() {
            Some(host) => host.external(name, args),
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
        let data = (self.files)(&name);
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
            .with_viewport_dimensions(size.0, size.1, 1.0)
            // The engine's: the view is the window, no scaling, centred (SetViewScaleMode(0), SetViewAlignment(0)); the
            // movies lay themselves out against Stage.width and Stage.height.
            .with_scale_mode(StageScaleMode::NoScale, true)
            .with_align(StageAlign::empty(), true)
            .with_movie(movie)
            .with_autoplay(true)
            .build();
        // The movies' own stage colour (grey) is not part of the interface: over the game, only what they draw shows.
        player
            .lock()
            .unwrap()
            .set_background_color(Some(ruffle_core::Color::TRANSPARENT));
        Ok(Self {
            player,
            executor,
            shared,
            preloaded: false,
        })
    }

    /// Plays `swf` on `device`, drawing into a texture of Ruffle's own (`texture`) that is `size` pixels.
    pub fn on_device(
        device: Device,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
    ) -> Result<Self, String> {
        let descriptors = Arc::new(Descriptors::new(
            device.instance,
            device.adapter,
            device.device,
            device.queue,
        ));
        let target = TextureTarget::new(&descriptors.device, size).map_err(|e| e.to_string())?;
        let backend = WgpuRenderBackend::new(descriptors, target).map_err(|e| e.to_string())?;
        Self::new(Box::new(backend), swf, name, size, files, host, init)
    }

    /// The texture the movie is drawn in (Rgba8Unorm). It is a new one after a `resize`.
    pub fn texture(&mut self) -> Option<wgpu::Texture> {
        self.with_player(|p| {
            let renderer: &mut dyn std::any::Any = p.renderer_mut();
            renderer
                .downcast_mut::<WgpuRenderBackend<TextureTarget>>()
                .map(|b| b.target().get_texture())
        })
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

    /// The engine's side, after the player is made.
    pub fn set_host(&mut self, host: Box<dyn Host>) {
        *self.shared.host.borrow_mut() = Some(host);
    }

    pub fn is_ready(&self) -> bool {
        self.preloaded
    }

    pub fn render(&mut self) {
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
            scale_factor: 1.0,
        });
    }

    pub fn mouse_move(&mut self, x: f64, y: f64) {
        self.player
            .lock()
            .unwrap()
            .handle_event(PlayerEvent::MouseMove { x, y });
    }

    pub fn mouse_button(&mut self, x: f64, y: f64, down: bool) {
        let mut player = self.player.lock().unwrap();
        let event = if down {
            PlayerEvent::MouseDown {
                x,
                y,
                button: MouseButton::Left,
                index: None,
            }
        } else {
            PlayerEvent::MouseUp {
                x,
                y,
                button: MouseButton::Left,
            }
        };
        player.handle_event(event);
    }

    /// What the movie traced (`trace()`, and the player's warnings), taken.
    pub fn take_traces(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.traces.borrow_mut())
    }

    /// The fscommands the movie sent, taken.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.commands.borrow_mut())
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
