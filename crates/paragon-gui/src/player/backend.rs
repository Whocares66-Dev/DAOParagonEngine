//! Ruffle backend adapters: log capture, `fscommand` dispatch, `ExternalInterface` bridge, and file navigator.

use super::observers::Observers;
use super::{Files, Host, HtmlImages, Reply, debug_enabled};
use crate::bridge;
use crate::input::MovieInput;
use ruffle_core::backend::log::LogBackend;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullSpawner, OwnedFuture, Request, SuccessResponse,
};
use ruffle_core::backend::ui::{
    DialogResultFuture, FileFilter, FontDefinition, FullscreenError, LanguageIdentifier, MouseCursor,
    MultiDialogResultFuture, NullUiBackend, UiBackend,
};
use ruffle_core::external::{ExternalInterfaceProvider, FsCommandProvider, Value};
use ruffle_core::font::FontQuery;
use ruffle_core::indexmap::IndexMap;
use ruffle_core::loader::Error as LoadError;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use url::{ParseError, Url};

pub(super) struct Shared {
    pub(super) host: RefCell<Option<Box<dyn Host>>>,
    /// Optional direct decoded-RGBA image loader for HTML `<img>`, avoiding PNG encode→decode round-trips.
    pub(super) html_images: RefCell<Option<HtmlImages>>,
    /// An fscommand's answer not yet moved into the movie's `_root.fsc_retval` and `fsc_retval2` (see `bridge.as`).
    pub(super) retval: RefCell<Option<Value>>,
    pub(super) retval2: RefCell<Option<Value>>,
    pub(super) observers: RefCell<Observers>,
    /// What the movie root keeps of the engine's input: the focus flag, the keys down, the toggle keys (`input.rs`),
    /// which the movie's `Key.isDown` and `Key.isToggled` read (`bridge.as`).
    pub(super) input: RefCell<MovieInput>,
    pub(super) getter_registered: Cell<bool>,
    pub(super) traces: RefCell<Vec<String>>,
    pub(super) commands: RefCell<Vec<String>>,
    pub(super) record_commands: Cell<bool>,
    /// Last cursor transition reported by Ruffle's `UiBackend::set_mouse_cursor`, forwarded to Scaleform's
    /// `Mouse.setCursorType`.
    pub(super) mouse_cursor: Cell<Option<MouseCursor>>,
    /// The variables kept for clips not yet made (`sticky.rs`), given each clip made at their path as it is made.
    pub(super) sticky: RefCell<crate::sticky::Sticky<Value>>,
    /// The movie's count of `AdvanceFrame`s since its last step (`GuiMovie` +0x104, compared with 2 in
    /// `GuiFSCommand::AdvanceFrame` 0x0051CCC0; `GuiMovie::Step` 0x0051ADA0 sets it to 0 after its advance, 0x0051AE48).
    /// The one count: the host's `AdvanceFrame` fscommand does nothing.
    pub(super) advance_frame_count: Cell<i32>,
    /// Active UI locale reported to ActionScript (`System.capabilities.language`), defaulting to `en-US`.
    pub(super) language: RefCell<Option<LanguageIdentifier>>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            host: RefCell::default(),
            html_images: RefCell::default(),
            retval: RefCell::default(),
            retval2: RefCell::default(),
            observers: RefCell::default(),
            input: RefCell::default(),
            getter_registered: Cell::new(false),
            traces: RefCell::default(),
            commands: RefCell::default(),
            record_commands: Cell::new(true),
            mouse_cursor: Cell::new(None),
            sticky: RefCell::default(),
            advance_frame_count: Cell::new(0),
            language: RefCell::new(None),
        }
    }
}

thread_local! {
    // GFxLoaderImpl (0x00915840) shares an in-memory clipboard across its movies.
    // Paragon's movies all run on the UI thread.
    static CLIPBOARD: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Ruffle UI backend that captures cursor type changes (`Arrow`/`Hand`/`IBeam`) so [`super::Gui`] can notify
/// Scaleform's `Mouse.setCursorType` callback just like GFx does, backs clipboard copy/paste for text fields,
/// and serves synchronous Scaleform `img://` / `imgps://` loads for both `MovieClip.loadMovie` and HTML `<img>`.
pub(super) struct Ui {
    shared: Rc<Shared>,
    files: Rc<Files>,
    inner: NullUiBackend,
}

impl Ui {
    pub(super) fn new(shared: Rc<Shared>, files: Rc<Files>) -> Self {
        Self {
            shared,
            files,
            inner: NullUiBackend::new(),
        }
    }
}

fn is_img_url(url: &str) -> bool {
    url.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("img://"))
        || url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imgps://"))
}

/// Converts straight RGBA8 pixels in-place to premultiplied alpha as required by Ruffle's `BitmapFormat::Rgba`
/// (whose `bitmap.wgsl` shader expects premultiplied textures and outputs transparent `a == 0` texels directly into a
/// premultiplied blend target; unpremultiplied `(255, 255, 255, 0)` pixels otherwise render as solid white boxes).
fn premultiply_rgba(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            px[0] = ((u16::from(px[0]) * a + 127) / 255) as u8;
            px[1] = ((u16::from(px[1]) * a + 127) / 255) as u8;
            px[2] = ((u16::from(px[2]) * a + 127) / 255) as u8;
        }
    }
}

fn decode_html_bitmap(bytes: &[u8]) -> Option<ruffle_render::bitmap::Bitmap<'static>> {
    if bytes.starts_with(b"\x89PNG") {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        let (w, h) = img.dimensions();
        let mut rgba = img.into_raw();
        premultiply_rgba(&mut rgba);
        return Some(ruffle_render::bitmap::Bitmap::new(
            w,
            h,
            ruffle_render::bitmap::BitmapFormat::Rgba,
            rgba,
        ));
    }
    if bytes.starts_with(b"FWS")
        && let Ok(buf) = ruffle_core::swf::decompress_swf(bytes)
        && let Ok(parsed) = ruffle_core::swf::parse_swf(&buf)
    {
        for tag in parsed.tags {
            if let ruffle_core::swf::Tag::DefineBitsLossless(b) = tag
                && b.format == ruffle_core::swf::BitmapFormat::Rgb32
            {
                use std::io::Read as _;
                let mut decoder = flate2::read::ZlibDecoder::new(b.data);
                let mut argb = Vec::new();
                decoder.read_to_end(&mut argb).ok()?;
                let expected = usize::from(b.width) * usize::from(b.height) * 4;
                if argb.len() == expected {
                    let mut rgba = Vec::with_capacity(expected);
                    let has_alpha = b.version == 2;
                    for &[a, r, g, bl] in argb.as_chunks::<4>().0 {
                        if has_alpha {
                            // `DefineBitsLossless2` stores premultiplied ARGB, matching `BitmapFormat::Rgba`.
                            if a == 0 {
                                rgba.extend_from_slice(&[0, 0, 0, 0]);
                            } else {
                                rgba.extend_from_slice(&[r.min(a), g.min(a), bl.min(a), a]);
                            }
                        } else {
                            rgba.extend_from_slice(&[r, g, bl, 255]);
                        }
                    }
                    return Some(ruffle_render::bitmap::Bitmap::new(
                        u32::from(b.width),
                        u32::from(b.height),
                        ruffle_render::bitmap::BitmapFormat::Rgba,
                        rgba,
                    ));
                }
            }
        }
    }
    None
}

impl UiBackend for Ui {
    fn mouse_visible(&self) -> bool {
        self.inner.mouse_visible()
    }

    fn set_mouse_visible(&mut self, visible: bool) {
        self.inner.set_mouse_visible(visible);
    }

    fn set_mouse_cursor(&mut self, cursor: MouseCursor) {
        self.shared.mouse_cursor.set(Some(cursor));
    }

    fn has_avm1_clip_variables(&self) -> bool {
        !self.shared.sticky.borrow().is_empty()
    }

    /// `FUN_00958480` (`GFxMovieRoot::ResolveStickyVariables`), called from a clip's making: the variables kept for its
    /// path, the ones not permanent let go as they are given.
    fn avm1_clip_variables(&mut self, path: &str) -> Vec<(String, Value)> {
        self.shared.sticky.borrow_mut().resolve(path)
    }

    fn clipboard_content(&mut self) -> String {
        #[cfg(all(windows, not(test)))]
        if let Some(text) = win32_clipboard::get() {
            CLIPBOARD.set(text);
        }
        CLIPBOARD.with_borrow(Clone::clone)
    }

    fn set_clipboard_content(&mut self, content: String) {
        #[cfg(all(windows, not(test)))]
        win32_clipboard::set(&content);
        CLIPBOARD.set(content);
    }

    fn set_fullscreen(&mut self, is_full: bool) -> Result<(), FullscreenError> {
        self.inner.set_fullscreen(is_full)
    }

    fn display_root_movie_download_failed_message(&self, invalid_swf: bool, fetch_error: String) {
        self.inner
            .display_root_movie_download_failed_message(invalid_swf, fetch_error);
    }

    fn message(&self, message: &str) {
        self.inner.message(message);
    }

    fn open_virtual_keyboard(&self) {
        self.inner.open_virtual_keyboard();
    }

    fn close_virtual_keyboard(&self) {
        self.inner.close_virtual_keyboard();
    }

    fn language(&self) -> LanguageIdentifier {
        self.shared
            .language
            .borrow()
            .clone()
            .unwrap_or_else(|| self.inner.language())
    }

    fn display_unsupported_video(&self, url: Url) {
        self.inner.display_unsupported_video(url);
    }

    fn load_device_font(&self, query: &FontQuery, register: &mut dyn FnMut(FontDefinition)) {
        self.inner.load_device_font(query, register);
    }

    fn sort_device_fonts(&self, query: &FontQuery, register: &mut dyn FnMut(FontDefinition)) -> Vec<FontQuery> {
        self.inner.sort_device_fonts(query, register)
    }

    fn display_file_open_dialog(&mut self, filters: Vec<FileFilter>) -> Option<DialogResultFuture> {
        self.inner.display_file_open_dialog(filters)
    }

    fn display_file_open_dialog_multiple(&mut self, filters: Vec<FileFilter>) -> Option<MultiDialogResultFuture> {
        self.inner.display_file_open_dialog_multiple(filters)
    }

    fn display_file_save_dialog(&mut self, file_name: String, title: String) -> Option<DialogResultFuture> {
        self.inner.display_file_save_dialog(file_name, title)
    }

    fn close_file_dialog(&mut self) {
        self.inner.close_file_dialog();
    }

    fn load_html_image(&self, url: &str) -> Option<ruffle_render::bitmap::Bitmap<'static>> {
        if !is_img_url(url) {
            return None;
        }
        // Direct decoded RGBA path: avoids PNG encode→decode round-trips and stage-sized SWF wrappers.
        if let Some(loader) = self.shared.html_images.borrow().as_ref()
            && let Some(mut img) = loader(url)
        {
            premultiply_rgba(&mut img.rgba);
            return Some(ruffle_render::bitmap::Bitmap::new(
                img.width,
                img.height,
                ruffle_render::bitmap::BitmapFormat::Rgba,
                img.rgba,
            ));
        }
        // Fallback for `Files`-only callers: check the URL without `?Width=&Height=` FIRST so a host
        // that wraps queried URLs in an `image_as_swf` stage container does not build and discard one.
        if let Some((base, _)) = url.split_once('?')
            && let Some(raw) = (self.files)(base)
            && let Some(bmp) = decode_html_bitmap(&raw)
        {
            return Some(bmp);
        }
        let bytes = (self.files)(url)?;
        decode_html_bitmap(&bytes)
    }

    fn load_sync_movie(&self, url: &str) -> Option<(String, Vec<u8>)> {
        if !is_img_url(url) {
            return None;
        }
        let data = (self.files)(url)?;
        Some((url.to_owned(), data.to_vec()))
    }
}

pub(super) struct Log(pub(super) Rc<Shared>);

impl LogBackend for Log {
    fn avm_trace(&self, message: &str) {
        self.0.traces.borrow_mut().push(message.to_owned());
    }

    fn avm_warning(&self, message: &str) {
        self.0.traces.borrow_mut().push(format!("warning: {message}"));
    }
}

pub(super) struct Fs(pub(super) Rc<Shared>);

impl FsCommandProvider for Fs {
    fn on_fs_command_with_context(
        &self,
        context: &mut ruffle_core::context::UpdateContext<'_>,
        command: &str,
        args: &str,
    ) -> bool {
        if command == "AdvanceFrame" {
            if self.0.record_commands.get() {
                self.0.commands.borrow_mut().push(format!("{command}({args})"));
            }
            let mut count = self.0.advance_frame_count.get();
            if paragon_core::gui::system::gui_fs_command_advance_frame(&mut count).is_some() {
                self.0.advance_frame_count.set(count);
                ruffle_core::Player::advance_zero_context(context);
            }
            return true;
        }
        self.on_fs_command(command, args)
    }

    fn on_fs_command(&self, command: &str, args: &str) -> bool {
        if self.0.record_commands.get() {
            self.0.commands.borrow_mut().push(format!("{command}({args})"));
        }
        // The movie's own observers. `GuiFSCommand::RemoveTokenObserver` 0x0051B570: its argument the label
        // (0x0051B59C). `RemoveTokenObserverByID` 0x005207A0: the id the argument's stream reads (0 for none). Neither
        // answers, `fsc_retval` left as it is. `AddTokenObserver` 0x0051B3E0: "<label> <extra> <path>", the path
        // after the second space (the whole argument without one: `npos + 1` is 0), its id the answer.
        match command {
            "RemoveTokenObserver" => {
                self.0.observers.borrow_mut().remove_token_observer(args);
                return true;
            }
            "RemoveTokenObserverByID" => {
                let id = paragon_core::scripting::strings::wcstoul(args);
                self.0.observers.borrow_mut().remove_token_observer_by_id(i64::from(id));
                return true;
            }
            "AddTokenObserver" => {
                let label = args.split(' ').next().unwrap_or(args);
                let path = args.splitn(3, ' ').nth(2).unwrap_or(args);
                let id = self.0.observers.borrow_mut().legacy(Some(label.to_owned()), path);
                *self.0.retval.borrow_mut() = Some(Value::Number(id as f64));
                return true;
            }
            _ => {}
        }
        let answer = match self.0.host.borrow_mut().as_mut() {
            Some(host) => host.fscommand(command, args),
            None => None,
        };
        // `SetFSCommandReturnValue` 0x00518830 writes the variables the command answers, and only those.
        if let Some(Reply(first, second)) = answer {
            *self.0.retval.borrow_mut() = Some(first);
            if second.is_some() {
                *self.0.retval2.borrow_mut() = second;
            }
        }
        true
    }
}

pub(super) struct External(pub(super) Rc<Shared>);

impl ExternalInterfaceProvider for External {
    fn call_method(&self, _context: &mut ruffle_core::context::UpdateContext<'_>, name: &str, args: &[Value]) -> Value {
        if !name.starts_with("dao") && debug_enabled() {
            eprintln!("gui external {name} {args:?}");
        }
        // The bridge's own question: the answer not yet moved into the movie's variable, undefined for none.
        if name == bridge::RETVAL {
            return self.0.retval.borrow_mut().take().unwrap_or(Value::Undefined);
        }
        if name == bridge::RETVAL2 {
            return self.0.retval2.borrow_mut().take().unwrap_or(Value::Undefined);
        }
        // `Key.isDown` and `Key.isToggled`: the movie root's keyboard state, not Ruffle's.
        if let (bridge::KEY_DOWN | bridge::KEY_TOGGLED, Some(Value::Number(code))) = (name, args.first()) {
            let input = self.0.input.borrow();
            let code = *code as u32;
            return Value::Bool(if name == bridge::KEY_DOWN {
                input.is_down(code)
            } else {
                input.toggled(code)
            });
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
        // `GuiExternal::AddTokenObserverWithID` 0x0051CEA0: the id (made unsigned), the path and, with a third
        // argument, the delay (`GuiMovie::AddTokenObserverWithID` 0x0051A4A0); the id is the answer.
        if name == "AddTokenObserverWithID"
            && let [Value::Number(id), Value::String(path), rest @ ..] = args
        {
            let id = i64::from(*id as u32);
            let delay = match rest.first() {
                Some(Value::Number(delay)) => *delay as f32,
                _ => 0.0,
            };
            self.0.observers.borrow_mut().add(id, path.clone(), delay);
            return Value::Number(id as f64);
        }
        match self.0.host.borrow_mut().as_mut() {
            Some(host) => host.external(name, args),
            None => Value::Undefined,
        }
    }

    fn on_callback_available(&self, name: &str) {
        if name == bridge::GET {
            self.0.getter_registered.set(true);
        }
    }

    fn get_id(&self) -> Option<String> {
        None
    }
}

struct Response {
    url: String,
    data: Arc<[u8]>,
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
        Box::pin(async move { Ok(self.data.to_vec()) })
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
            Some(self.data.to_vec())
        };
        Box::pin(async move { Ok(chunk) })
    }

    fn expected_length(&self) -> Result<Option<u64>, LoadError> {
        Ok(Some(self.data.len() as u64))
    }
}

pub(super) struct Navigator {
    pub(super) spawner: NullSpawner,
    pub(super) files: Rc<Files>,
}

impl NavigatorBackend for Navigator {
    fn navigate_to_url(&self, _url: &str, _target: &str, _vars: Option<(NavigationMethod, IndexMap<String, String>)>) {}

    fn fetch(&self, request: Request) -> OwnedFuture<Box<dyn SuccessResponse>, ErrorResponse> {
        // The resource provider takes the authored name. Ruffle parses the response URL
        // separately for the imported movie's sandbox and query parameters.
        let name = request.url();
        let data = (self.files)(name);
        let url = self.resolve_url(name).map_or_else(|_| name.to_owned(), String::from);
        if debug_enabled() {
            eprintln!("gui fetch {url}: {}", data.as_ref().map_or(-1, |d| d.len() as i64));
        }
        Box::pin(async move {
            if let Some(data) = data {
                Ok(Box::new(Response { url, data, sent: false }) as Box<dyn SuccessResponse>)
            } else {
                let name = url.rsplit('/').next().unwrap_or("");
                Err(ErrorResponse {
                    error: LoadError::FetchError(format!("no file {name}")),
                    url,
                })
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

#[cfg(test)]
mod tests {
    use super::*;
    use ruffle_core::backend::navigator::NullExecutor;

    #[test]
    fn movie_import_keeps_the_resource_key_and_reports_an_absolute_url() {
        let executor = NullExecutor::new();
        let files: Rc<Files> = Rc::new(Box::new(|key| match key {
            "gfxfontlib.swf" | "img://icon.dds" => Some(Arc::from([42u8])),
            _ => None,
        }));
        let navigator = Navigator {
            spawner: executor.spawner(),
            files,
        };
        for (key, expected) in [
            ("gfxfontlib.swf", "game:///gfxfontlib.swf"),
            ("img://icon.dds", "img://icon.dds"),
        ] {
            let Ok(response) = futures::executor::block_on(navigator.fetch(Request::get(key.into()))) else {
                panic!("failed to find {key}");
            };
            assert_eq!(response.url(), expected);
        }
    }

    #[test]
    fn ui_backend_retains_clipboard_text_across_copy_and_paste() {
        let files: Rc<Files> = Rc::new(Box::new(|_| None));
        let mut ui = Ui::new(Rc::new(Shared::default()), files);
        assert_eq!(ui.clipboard_content(), "");
        ui.set_clipboard_content("Warden".to_owned());
        assert_eq!(ui.clipboard_content(), "Warden");
    }

    #[test]
    fn html_image_fallback_checks_base_url_before_queried_url() {
        let requested = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen = requested.clone();
        let png: Arc<[u8]> = Arc::from(crate::gfx::encode_png_uncompressed(&paragon_assets::atlas::Image {
            width: 2,
            height: 2,
            rgba: [10, 20, 30, 255].repeat(4),
        }));
        let files: Rc<Files> = Rc::new(Box::new(move |url| {
            seen.borrow_mut().push(url.to_owned());
            (url == "img://portrait_a0.dds").then(|| png.clone())
        }));
        let ui = Ui::new(Rc::new(Shared::default()), files);
        let bmp = ui
            .load_html_image("img://portrait_a0.dds?Width=76&Height=76")
            .expect("base PNG resolved");
        assert_eq!((bmp.width(), bmp.height()), (2, 2));
        assert_eq!(
            requested.borrow().as_slice(),
            ["img://portrait_a0.dds"],
            "queried URL must not be requested when base URL resolves"
        );
    }

    #[test]
    fn html_image_prefers_direct_rgba_loader_over_files() {
        let shared = Rc::new(Shared::default());
        *shared.html_images.borrow_mut() = Some(Box::new(|url| {
            (url == "img://icon.dds?Width=32&Height=32").then(|| paragon_assets::atlas::Image {
                width: 3,
                height: 4,
                rgba: vec![99; 3 * 4 * 4],
            })
        }));
        let files_called = Rc::new(Cell::new(0usize));
        let counter = files_called.clone();
        let files: Rc<Files> = Rc::new(Box::new(move |_| {
            counter.set(counter.get() + 1);
            None
        }));
        let ui = Ui::new(shared, files);
        let bmp = ui
            .load_html_image("img://icon.dds?Width=32&Height=32")
            .expect("direct RGBA resolved");
        assert_eq!((bmp.width(), bmp.height()), (3, 4));
        assert_eq!(files_called.get(), 0);
    }
}

#[cfg(all(windows, not(test)))]
mod win32_clipboard {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalSize(mem: *mut c_void) -> usize;
    }

    pub(super) fn get() -> Option<String> {
        // SAFETY: standard Win32 clipboard read; handle lock/unlock and CloseClipboard are always paired.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let max_units = GlobalSize(handle) / size_of::<u16>();
                if max_units == 0 {
                    return Some(String::new());
                }
                let ptr = GlobalLock(handle).cast::<u16>();
                if ptr.is_null() {
                    return None;
                }
                let units = std::slice::from_raw_parts(ptr, max_units);
                let len = units.iter().position(|&u| u == 0).unwrap_or(max_units);
                let text = String::from_utf16_lossy(&units[..len]);
                GlobalUnlock(handle);
                Some(text)
            })();
            CloseClipboard();
            result
        }
    }

    pub(super) fn set(text: &str) {
        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = units.len() * size_of::<u16>();
        // SAFETY: standard Win32 clipboard write; GlobalFree is called only if Windows does not take ownership.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return;
            }
            if EmptyClipboard() != 0 {
                let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
                if !handle.is_null() {
                    let ptr = GlobalLock(handle).cast::<u16>();
                    if ptr.is_null() {
                        GlobalFree(handle);
                    } else {
                        std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
                        GlobalUnlock(handle);
                        if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                            GlobalFree(handle);
                        }
                    }
                }
            }
            CloseClipboard();
        }
    }
}
