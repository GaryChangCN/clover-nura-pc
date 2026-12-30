//! Separate event queue: the compositor can report windows even when GTK is idle.
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixStream,
    },
    sync::mpsc,
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_seat::WlSeat},
    Connection, Dispatch, Proxy, QueueHandle,
};
#[path = "screen.rs"]
pub mod screen;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as KeyManager,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keys,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as handle, zwlr_foreign_toplevel_manager_v1 as manager,
};
type Manager = manager::ZwlrForeignToplevelManagerV1;
type Handle = handle::ZwlrForeignToplevelHandleV1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: u32,
    pub name: String,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}
pub enum Request {
    Power,
    Blank,
    IdleTimeout,
    Focus(u32),
    Minimize(u32),
    Close(u32),
    Tap(u32, u32),
    Hide,
}
#[derive(Clone)]
pub struct Control(mpsc::Sender<Request>, std::rc::Rc<UnixStream>);
impl Control {
    pub fn send(&self, r: Request) {
        if self.0.send(r).is_ok() {
            let _ = (&*self.1).write(&[1]);
        }
    }
}
struct State {
    screen: screen::Screen,
    tasks: BTreeMap<u32, (Handle, Task)>,
    dirty: bool,
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore KeyManager);
delegate_noop!(State: ignore Keys);
impl Dispatch<Manager, ()> for State {
    fn event(
        s: &mut Self,
        _: &Manager,
        e: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Toplevel { toplevel } = e {
            let id = toplevel.id().protocol_id();
            s.tasks.insert(
                id,
                (
                    toplevel,
                    Task {
                        id,
                        ..Task::default()
                    },
                ),
            );
        }
    }
    wayland_client::event_created_child!(State,Manager,[manager::EVT_TOPLEVEL_OPCODE => (Handle,())]);
}
impl Dispatch<Handle, ()> for State {
    fn event(
        s: &mut Self,
        h: &Handle,
        e: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = h.id().protocol_id();
        let Some((_, t)) = s.tasks.get_mut(&id) else {
            return;
        };
        match e {
            handle::Event::AppId { app_id } => t.name = app_id,
            handle::Event::Title { title } => t.title = title,
            handle::Event::State { state } => {
                let has =
                    |v: handle::State| state.chunks_exact(4).any(|b| b == (v as u32).to_ne_bytes());
                t.active = has(handle::State::Activated);
                t.minimized = has(handle::State::Minimized);
            }
            handle::Event::Done => s.dirty = true,
            handle::Event::Closed => {
                s.tasks.remove(&id);
                h.destroy();
                s.dirty = true;
            }
            _ => (),
        }
    }
}

const MAP: &[u8] = b"xkb_keymap {
 xkb_keycodes { include \"evdev+aliases(qwerty)\" };
 xkb_types { include \"complete\" };
 xkb_compatibility { include \"complete\" };
 xkb_symbols { include \"pc+us+inet(evdev)\" };
};\0";

pub fn start() -> (Control, async_channel::Receiver<Vec<Task>>) {
    let (w, r) = UnixStream::pair().expect("wake socket");
    w.set_nonblocking(true).unwrap();
    let (tx, rx) = mpsc::channel();
    let (out, events) = async_channel::unbounded();
    std::thread::spawn(move || {
        if let Err(e) = run(r, rx, out) {
            eprintln!("Wayland: {e}");
        }
    });
    (Control(tx, w.into()), events)
}

fn run(
    mut wake: UnixStream,
    rx: mpsc::Receiver<Request>,
    out: async_channel::Sender<Vec<Task>>,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::fd::FromRawFd;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let seat = globals.bind::<WlSeat, _, _>(&q, 1..=1, ())?;
    let _tasks = globals.bind::<Manager, _, _>(&q, 1..=3, ())?;
    let keyboard = globals.bind::<KeyManager, _, _>(&q, 1..=1, ())?;
    let mut vk: Option<Keys> = None;
    let mut s = State {
        screen: screen::Screen::new(&globals, &q, &seat),
        tasks: BTreeMap::new(),
        dirty: true,
    };
    // Receive the panel name and its initial power mode before handling a cold-start key.
    queue.roundtrip(&mut s)?;
    queue.roundtrip(&mut s)?;
    let start = std::time::Instant::now();
    loop {
        queue.dispatch_pending(&mut s)?;
        if s.dirty {
            out.send_blocking(s.tasks.values().map(|(_, t)| t.clone()).collect())
                .ok();
            s.dirty = false;
        }
        conn.flush()?;
        let Some(guard) = conn.prepare_read() else {
            continue;
        };
        let mut fds = [conn.as_fd().as_raw_fd(), wake.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // Both descriptors remain borrowed throughout this blocking poll.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        if fds[0].revents != 0 {
            guard.read()?;
        } else {
            drop(guard)
        }
        if fds[1].revents == 0 {
            continue;
        }
        if wake.read(&mut [0; 256])? == 0 {
            return Ok(());
        }
        for msg in rx.try_iter() {
            match msg {
                Request::Power => s.screen.toggle(),
                Request::Blank => s.screen.blank(),
                Request::IdleTimeout => s.screen.reset(&q, &seat),
                Request::Tap(code, mods) => {
                    if vk.is_none() {
                        let fd = unsafe {
                            libc::memfd_create(c"clover-keymap".as_ptr(), libc::MFD_CLOEXEC)
                        };
                        if fd < 0 {
                            return Err(std::io::Error::last_os_error().into());
                        }
                        // A successful memfd_create transfers sole ownership here.
                        let mut map = unsafe { std::fs::File::from_raw_fd(fd) };
                        map.write_all(MAP)?;
                        std::io::Seek::rewind(&mut map)?;
                        let keys = keyboard.create_virtual_keyboard(&seat, &q, ());
                        keys.keymap(1, map.as_fd(), MAP.len() as u32);
                        vk = Some(keys);
                    }
                    let k = vk.as_ref().unwrap();
                    let ms = start.elapsed().as_millis() as u32;
                    if mods != 0 {
                        k.modifiers(mods, 0, 0, 0)
                    }
                    k.key(ms, code, 1);
                    k.key(ms, code, 0);
                    if mods != 0 {
                        k.modifiers(0, 0, 0, 0)
                    }
                }
                Request::Hide => {
                    if let Some(k) = vk.take() {
                        k.destroy()
                    }
                }
                Request::Focus(id) => {
                    if let Some((w, _)) = s.tasks.get(&id) {
                        w.unset_minimized();
                        w.activate(&seat)
                    }
                }
                Request::Minimize(id) => {
                    if let Some((w, _)) = s.tasks.get(&id) {
                        w.set_minimized()
                    }
                }
                Request::Close(id) => {
                    if let Some((w, _)) = s.tasks.get(&id) {
                        w.close()
                    }
                }
            }
        }
    }
}
