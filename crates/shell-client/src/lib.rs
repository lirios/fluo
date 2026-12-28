// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's side of `fluo_shell_v1`, the private link to the compositor.
//! See docs/architecture/shell-link.md.
//!
//! The compositor gives the shell a connection of its own for it, in
//! `FLUO_SHELL_SOCKET`, because only that connection may bind the protocol,
//! and the one Qt uses belongs to Qt. [`Link`] reads it from a thread of its
//! own, so that a busy user interface never stalls the compositor, and hands
//! what the compositor asks to a callback that runs on that thread.

use std::{
    env, fmt, io,
    net::Shutdown,
    os::{
        fd::{BorrowedFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    thread,
};

use fluo_shell_protocol::client::fluo_shell_v1::{self, FluoShellV1, KeyState};
use rustix::{
    io::{FdFlags, fcntl_setfd},
    net::sockopt::socket_peercred,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::{BindError, GlobalError, GlobalListContents, registry_queue_init},
    protocol::wl_registry::WlRegistry,
};

/// The variable with the descriptor of the connection
pub const SOCKET_VARIABLE: &str = "FLUO_SHELL_SOCKET";

/// The variable with the process id of the compositor, which made the
/// connection
pub const COMPOSITOR_VARIABLE: &str = "FLUO_COMPOSITOR_PID";

/// What the compositor asks of the shell
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Show the power choices, and tell [`Link::power_menu_shown`] with the
    /// serial once they are shown
    PowerMenu { serial: u32 },
    /// The keys of a shortcut of the shell were pressed or released. `name`
    /// is the key of the keybindings schema, and `time` is in milliseconds.
    Shortcut {
        name: String,
        pressed: bool,
        time: u32,
    },
    /// A brightness key set the screen to this much of its maximum
    Brightness { percent: u32 },
    /// The user is at another output, whose name this is. What follows is
    /// meant for it.
    ActiveOutput { name: String },
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The descriptor is not a connection that the compositor made, such as
    /// when the variable came from the shell that started this one
    NotTheCompositors(i32),
    Connect(wayland_client::ConnectError),
    Globals(GlobalError),
    /// The compositor does not offer the link to this client
    NotOffered(BindError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(error) => write!(f, "{error}"),
            Error::NotTheCompositors(fd) => {
                write!(f, "descriptor {fd} is not a connection from the compositor")
            }
            Error::Connect(error) => write!(f, "{error}"),
            Error::Globals(error) => write!(f, "{error}"),
            Error::NotOffered(error) => write!(f, "the compositor does not offer it: {error}"),
        }
    }
}

impl std::error::Error for Error {}

/// The link to the compositor, which lasts as long as this does
pub struct Link {
    shell: FluoShellV1,
    connection: Connection,
    /// To end the thread that reads
    socket: UnixStream,
}

struct State<F> {
    on_event: F,
    done: bool,
}

impl Link {
    /// Connects through the descriptor in `FLUO_SHELL_SOCKET`. Nothing is
    /// there when the compositor did not give one, as when the shell runs by
    /// itself.
    ///
    /// `on_event` is called from the thread that reads, and says whether to go
    /// on.
    pub fn connect_from_environment(
        on_event: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Option<Result<Link, Error>> {
        let fd: i32 = env::var(SOCKET_VARIABLE).ok()?.parse().ok()?;
        let compositor: u32 = env::var(COMPOSITOR_VARIABLE).ok()?.parse().ok()?;
        Some(adopt(fd, compositor).and_then(|socket| Link::connect(socket, on_event)))
    }

    /// Connects through `socket`, and binds the protocol
    pub fn connect(
        socket: UnixStream,
        on_event: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Result<Link, Error> {
        let own = socket.try_clone().map_err(Error::Io)?;
        let connection = Connection::from_socket(socket).map_err(Error::Connect)?;
        let (globals, mut queue) =
            registry_queue_init::<State<_>>(&connection).map_err(Error::Globals)?;
        let shell: FluoShellV1 = globals
            .bind(&queue.handle(), 1..=1, ())
            .map_err(Error::NotOffered)?;
        let mut state = State {
            on_event,
            done: false,
        };
        thread::Builder::new()
            .name("fluo-shell-link".into())
            .spawn(move || {
                // Ends with the connection, or when nothing wants to hear anymore
                while !state.done && queue.blocking_dispatch(&mut state).is_ok() {}
            })
            .map_err(Error::Io)?;
        Ok(Link {
            shell,
            connection,
            socket: own,
        })
    }

    /// Tells the compositor that the power choices of `serial` are shown,
    /// which stops it from suspending instead
    pub fn power_menu_shown(&self, serial: u32) {
        self.shell.power_menu_shown(serial);
        // Nothing else would send it before the next event
        let _ = self.connection.flush();
    }
}

/// Takes the descriptor, if the compositor made it. The variable also reaches
/// programs that do not have the descriptor, or have another one of that
/// number, so it is not taken on trust.
fn adopt(fd: i32, compositor: u32) -> Result<UnixStream, Error> {
    // SAFETY: only asked about, and nothing is done with it if it is not valid
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    // For a socket pair, the credentials are the ones of the process that made
    // it, whichever end this is
    let made_by = socket_peercred(borrowed).map_err(|_| Error::NotTheCompositors(fd))?;
    if made_by.pid.as_raw_nonzero().get() as u32 != compositor {
        return Err(Error::NotTheCompositors(fd));
    }
    // SAFETY: the compositor gave the shell this descriptor for this, and
    // nothing else in the shell uses the descriptor of this variable
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    // Applications started by the shell must not get it
    fcntl_setfd(&owned, FdFlags::CLOEXEC).map_err(|error| Error::Io(error.into()))?;
    Ok(UnixStream::from(owned))
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shell.destroy();
        let _ = self.connection.flush();
        // The thread that reads is blocked in the socket
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

impl<F> Dispatch<WlRegistry, GlobalListContents> for State<F> {
    fn event(
        _state: &mut Self,
        _proxy: &WlRegistry,
        _event: <WlRegistry as wayland_client::Proxy>::Event,
        _data: &GlobalListContents,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl<F: FnMut(Event) -> bool> Dispatch<FluoShellV1, ()> for State<F> {
    fn event(
        state: &mut Self,
        _proxy: &FluoShellV1,
        event: fluo_shell_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let event = match event {
            fluo_shell_v1::Event::PowerMenu { serial } => Event::PowerMenu { serial },
            fluo_shell_v1::Event::Shortcut {
                name,
                state: key_state,
                time,
            } => Event::Shortcut {
                name,
                pressed: key_state == WEnum::Value(KeyState::Pressed),
                time,
            },
            fluo_shell_v1::Event::Brightness { percent } => Event::Brightness { percent },
            fluo_shell_v1::Event::ActiveOutput { name } => Event::ActiveOutput { name },
            _ => return,
        };
        // What came with the one that said no is not heard either
        if !state.done && !(state.on_event)(event) {
            state.done = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc, Mutex,
            mpsc::{self, Receiver},
        },
        time::Duration,
    };

    use fluo_shell_protocol::server::fluo_shell_v1::{
        self as server_protocol, FluoShellV1 as Server,
    };
    use wayland_server::{
        Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New,
        backend::ClientData,
    };

    use super::*;

    /// A compositor that offers the link
    #[derive(Default)]
    struct Compositor {
        links: Vec<Server>,
        shown: Arc<Mutex<Vec<u32>>>,
    }

    struct Nobody;
    impl ClientData for Nobody {}

    impl GlobalDispatch<Server, ()> for Compositor {
        fn bind(
            state: &mut Self,
            _: &DisplayHandle,
            _: &Client,
            resource: New<Server>,
            _: &(),
            data_init: &mut DataInit<'_, Self>,
        ) {
            state.links.push(data_init.init(resource, ()));
        }
    }

    impl Dispatch<Server, ()> for Compositor {
        fn request(
            state: &mut Self,
            _: &Client,
            _: &Server,
            request: server_protocol::Request,
            _: &(),
            _: &DisplayHandle,
            _: &mut DataInit<'_, Self>,
        ) {
            if let server_protocol::Request::PowerMenuShown { serial } = request {
                state.shown.lock().unwrap().push(serial);
            }
        }
    }

    /// Serves one client in a thread, and sends it `asks` once it is bound
    fn serve(
        socket: UnixStream,
        offer: bool,
        asks: Vec<Event>,
    ) -> (Arc<Mutex<Vec<u32>>>, mpsc::Sender<()>) {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let (stop, stopped) = mpsc::channel::<()>();
        let state_shown = Arc::clone(&shown);
        thread::spawn(move || {
            let mut display = Display::<Compositor>::new().unwrap();
            if offer {
                display
                    .handle()
                    .create_global::<Compositor, Server, ()>(1, ());
            }
            display
                .handle()
                .insert_client(socket, Arc::new(Nobody))
                .unwrap();
            let mut state = Compositor {
                shown: state_shown,
                ..Default::default()
            };
            let mut asked = false;
            while stopped.try_recv().is_err() {
                display.dispatch_clients(&mut state).unwrap();
                if !asked && let Some(link) = state.links.first() {
                    for ask in &asks {
                        match ask {
                            Event::PowerMenu { serial } => link.power_menu(*serial),
                            Event::Shortcut {
                                name,
                                pressed,
                                time,
                            } => {
                                let state = if *pressed {
                                    server_protocol::KeyState::Pressed
                                } else {
                                    server_protocol::KeyState::Released
                                };
                                link.shortcut(name.clone(), state, *time);
                            }
                            Event::Brightness { percent } => link.brightness(*percent),
                            Event::ActiveOutput { name } => link.active_output(name.clone()),
                        }
                    }
                    asked = true;
                }
                display.flush_clients().unwrap();
                thread::sleep(Duration::from_millis(5));
            }
        });
        (shown, stop)
    }

    fn wait_for<T>(receiver: &Receiver<T>) -> T {
        receiver.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn the_compositor_asks_and_the_shell_answers() {
        let (server, client) = UnixStream::pair().unwrap();
        let asks = vec![
            Event::PowerMenu { serial: 7 },
            Event::PowerMenu { serial: 8 },
        ];
        let (shown, _stop) = serve(server, true, asks);
        let (events, heard) = mpsc::channel();
        let link = Link::connect(client, move |event| events.send(event).is_ok()).unwrap();

        assert_eq!(wait_for(&heard), Event::PowerMenu { serial: 7 });
        link.power_menu_shown(7);
        assert_eq!(wait_for(&heard), Event::PowerMenu { serial: 8 });
        link.power_menu_shown(8);

        for _ in 0..500 {
            if shown.lock().unwrap().len() == 2 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*shown.lock().unwrap(), [7, 8]);
    }

    #[test]
    fn the_shell_hears_of_its_shortcuts() {
        let (server, client) = UnixStream::pair().unwrap();
        let shortcut = |pressed, time| Event::Shortcut {
            name: "volume-up".into(),
            pressed,
            time,
        };
        let asks = vec![shortcut(true, 10), shortcut(false, 20)];
        let (_shown, _stop) = serve(server, true, asks);
        let (events, heard) = mpsc::channel();
        let _link = Link::connect(client, move |event| events.send(event).is_ok()).unwrap();

        assert_eq!(wait_for(&heard), shortcut(true, 10));
        assert_eq!(wait_for(&heard), shortcut(false, 20));
    }

    #[test]
    fn the_shell_hears_of_the_brightness() {
        let (server, client) = UnixStream::pair().unwrap();
        let asks = vec![Event::Brightness { percent: 40 }];
        let (_shown, _stop) = serve(server, true, asks);
        let (events, heard) = mpsc::channel();
        let _link = Link::connect(client, move |event| events.send(event).is_ok()).unwrap();

        assert_eq!(wait_for(&heard), Event::Brightness { percent: 40 });
    }

    #[test]
    fn the_shell_hears_which_output_the_user_is_at_before_what_is_for_it() {
        let (server, client) = UnixStream::pair().unwrap();
        let output = Event::ActiveOutput {
            name: "DP-1".into(),
        };
        let asks = vec![output.clone(), Event::Brightness { percent: 40 }];
        let (_shown, _stop) = serve(server, true, asks);
        let (events, heard) = mpsc::channel();
        let _link = Link::connect(client, move |event| events.send(event).is_ok()).unwrap();

        assert_eq!(wait_for(&heard), output);
        assert_eq!(wait_for(&heard), Event::Brightness { percent: 40 });
    }

    #[test]
    fn a_compositor_that_does_not_offer_the_link_is_an_error() {
        let (server, client) = UnixStream::pair().unwrap();
        let (_shown, _stop) = serve(server, false, vec![]);
        let error = Link::connect(client, |_| true).err().unwrap();
        assert!(matches!(error, Error::NotOffered(_)), "{error}");
    }

    #[test]
    fn nothing_listening_ends_the_thread() {
        let (server, client) = UnixStream::pair().unwrap();
        let asks = vec![
            Event::PowerMenu { serial: 1 },
            Event::PowerMenu { serial: 2 },
        ];
        let (_shown, _stop) = serve(server, true, asks);
        let (calls, called) = mpsc::channel();
        let _link = Link::connect(client, move |_| {
            calls.send(()).unwrap();
            false
        })
        .unwrap();
        wait_for(&called);
        // Not asked again once it said no
        assert!(called.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn only_a_connection_that_the_compositor_made_is_taken() {
        use std::{fs::File, os::fd::IntoRawFd};

        let me = std::process::id();
        let (made, _other) = UnixStream::pair().unwrap();
        // Made by this process, which stands for the compositor
        let fd = made.into_raw_fd();
        assert!(adopt(fd, me).is_ok());

        // Someone else is the compositor
        let (made, _other) = UnixStream::pair().unwrap();
        let fd = made.into_raw_fd();
        let error = adopt(fd, me + 1).err().unwrap();
        assert!(matches!(error, Error::NotTheCompositors(_)), "{error}");
        // Still ours to close, as it was not taken
        drop(unsafe { OwnedFd::from_raw_fd(fd) });

        // Not a socket, and not a descriptor at all
        let file = File::open("/dev/null").unwrap();
        assert!(adopt(file.into_raw_fd(), me).is_err());
        assert!(adopt(9999, me).is_err());
    }

    #[test]
    fn without_a_descriptor_there_is_no_link() {
        // SAFETY: no other test of this crate reads the environment
        unsafe { env::remove_var(SOCKET_VARIABLE) };
        assert!(Link::connect_from_environment(|_| true).is_none());
    }
}
