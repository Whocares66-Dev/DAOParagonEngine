//! Ruffle backend adapters: log capture, `fscommand` dispatch, `ExternalInterface` bridge, and file navigator.

use super::observers::Observers;
use super::{Files, Host, Reply, debug_enabled};
use crate::bridge;
use ruffle_core::backend::log::LogBackend;
use ruffle_core::backend::navigator::{
    ErrorResponse, NavigationMethod, NavigatorBackend, NullSpawner, OwnedFuture, Request, SuccessResponse,
};
use ruffle_core::external::{ExternalInterfaceProvider, FsCommandProvider, Value};
use ruffle_core::indexmap::IndexMap;
use ruffle_core::loader::Error as LoadError;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use url::{ParseError, Url};

pub(super) struct Shared {
    pub(super) host: RefCell<Option<Box<dyn Host>>>,
    /// The answer to the last fscommand, read back by the script through `_root.fsc_retval` (see `bridge`).
    pub(super) retval: RefCell<Option<Value>>,
    pub(super) retval2: RefCell<Option<Value>>,
    pub(super) observers: RefCell<Observers>,
    pub(super) traces: RefCell<Vec<String>>,
    pub(super) commands: RefCell<Vec<String>>,
    pub(super) record_commands: Cell<bool>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            host: RefCell::default(),
            retval: RefCell::default(),
            retval2: RefCell::default(),
            observers: RefCell::default(),
            traces: RefCell::default(),
            commands: RefCell::default(),
            record_commands: Cell::new(true),
        }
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

pub(super) struct Navigator {
    pub(super) spawner: NullSpawner,
    pub(super) files: Files,
}

impl NavigatorBackend for Navigator {
    fn navigate_to_url(&self, _url: &str, _target: &str, _vars: Option<(NavigationMethod, IndexMap<String, String>)>) {}

    fn fetch(&self, request: Request) -> OwnedFuture<Box<dyn SuccessResponse>, ErrorResponse> {
        let url = request.url().to_owned();
        let data = (self.files)(&url);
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
