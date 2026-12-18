//! Ruffle backend adapters: log capture, `fscommand` dispatch, `ExternalInterface` bridge, and file navigator.

use super::observers::Observers;
use super::{Files, Host, Reply, debug_enabled};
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
use std::time::Duration;
use url::{ParseError, Url};

pub(super) struct Shared {
    pub(super) host: RefCell<Option<Box<dyn Host>>>,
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
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            host: RefCell::default(),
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
        }
    }
}

thread_local! {
    // GFxLoaderImpl (0x00915840) shares an in-memory clipboard across its movies.
    // Paragon's movies all run on the UI thread.
    static CLIPBOARD: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Ruffle UI backend that captures cursor type changes (`Arrow`/`Hand`/`IBeam`) so [`super::Gui`] can notify
/// Scaleform's `Mouse.setCursorType` callback just like GFx does.
pub(super) struct Ui {
    shared: Rc<Shared>,
    inner: NullUiBackend,
}

impl Ui {
    pub(super) fn new(shared: Rc<Shared>) -> Self {
        Self {
            shared,
            inner: NullUiBackend::new(),
        }
    }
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
        CLIPBOARD.with_borrow(Clone::clone)
    }

    fn set_clipboard_content(&mut self, content: String) {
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
        self.inner.language()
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

/// An empty or blank string, marked with a leading character 1 (the bridge takes it off): Ruffle hands a movie of SWF 8
/// or below the string "null" for it, which is Flash Player's, not the engine's.
fn marked(value: Value) -> Value {
    match value {
        Value::String(mut s) if s.trim().is_empty() => {
            s.insert(0, char::from(1));
            Value::String(s)
        }
        other => other,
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
            return marked(self.0.retval.borrow_mut().take().unwrap_or(Value::Undefined));
        }
        if name == bridge::RETVAL2 {
            return marked(self.0.retval2.borrow_mut().take().unwrap_or(Value::Undefined));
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
            Some(host) => marked(host.external(name, args)),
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

pub(super) struct Navigator {
    pub(super) spawner: NullSpawner,
    pub(super) files: Files,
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
        let navigator = Navigator {
            spawner: executor.spawner(),
            files: Box::new(|key| match key {
                "gfxfontlib.swf" | "img://icon.dds" => Some(vec![42]),
                _ => None,
            }),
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
}
