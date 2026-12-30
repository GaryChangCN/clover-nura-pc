//! A disposable Wayland client for relative touch input. Dropping the control
//! socket tears down the input surface, even if the Dock shuts down mid-drag.
use std::{
    collections::BTreeMap,
    os::{
        fd::{AsFd, AsRawFd},
        unix::net::UnixStream,
    },
};
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_pointer::{Axis, AxisSource, ButtonState},
        wl_region::WlRegion,
        wl_registry::WlRegistry,
        wl_seat::WlSeat,
        wl_surface::WlSurface,
        wl_touch::{self, WlTouch},
    },
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::wp::{
    single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1 as Pixel,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};
use wayland_protocols_wlr::{
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1 as Shell},
        zwlr_layer_surface_v1::{self as layer, Anchor, ZwlrLayerSurfaceV1 as Panel},
    },
    virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
    },
};
const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
#[derive(Debug, PartialEq)]
enum Action {
    Move(f64, f64),
    Press,
    Release,
    Click(u32),
    Scroll(i32),
    Stop,
    Exit,
}
#[derive(Default)]
struct Pad {
    fingers: BTreeMap<i32, (f64, f64)>,
    count: usize,
    start: u32,
    last: u32,
    anchor: (f64, f64),
    last_tap: Option<(u32, f64, f64)>,
    moved: bool,
    dragging: bool,
    second: bool,
    scroll: f64,
}
impl Pad {
    fn down(&mut self, id: i32, x: f64, y: f64, t: u32) -> Vec<Action> {
        if self.fingers.is_empty() {
            self.second = self.last_tap.take().is_some_and(|(time, a, b)| {
                t.wrapping_sub(time) < 350 && (a - x).hypot(b - y) < 52.
            });
            self.start = t;
            self.last = t;
            self.anchor = (x, y);
            self.count = 0;
            self.moved = false;
            self.scroll = 0.;
        }
        self.fingers.insert(id, (x, y));
        self.count = self.count.max(self.fingers.len());
        if self.count >= 3 {
            let mut actions = self.cancel();
            actions.push(Action::Exit);
            return actions;
        }
        if self.count == 2 && self.dragging {
            self.dragging = false;
            return vec![Action::Release];
        }
        vec![]
    }
    fn motion(&mut self, id: i32, x: f64, y: f64, t: u32) -> Vec<Action> {
        let Some((a, b)) = self.fingers.insert(id, (x, y)) else {
            self.fingers.remove(&id);
            return vec![];
        };
        if self.fingers.len() != self.count {
            return vec![];
        }
        let (dx, dy) = (x - a, y - b);
        if self.count == 2 {
            self.scroll += dy / 2.;
            if self.scroll.abs() >= 6. {
                self.moved = true;
            }
            let steps = (self.scroll / 24.).trunc() as i32;
            if steps == 0 {
                return vec![];
            }
            self.scroll -= steps as f64 * 24.;
            return vec![Action::Scroll(-steps)];
        }
        let elapsed = t.wrapping_sub(self.last).clamp(5, 50) as f64;
        self.last = t;
        let mut out = vec![];
        if !self.moved {
            if (x - self.anchor.0).hypot(y - self.anchor.1) < 5. {
                return out;
            }
            self.moved = true;
            if self.second {
                self.dragging = true;
                out.push(Action::Press);
            }
        }
        let gain = (0.42 + dx.hypot(dy) / elapsed * 1.25).clamp(0.42, 3.6);
        out.push(Action::Move(dx * gain, dy * gain));
        out
    }
    fn up(&mut self, id: i32, t: u32) -> Vec<Action> {
        if self.fingers.remove(&id).is_none() || !self.fingers.is_empty() {
            return vec![];
        }
        if self.dragging || (self.moved && self.count == 2) {
            return self.cancel();
        }
        if !self.moved && t.wrapping_sub(self.start) < 330 {
            if self.count == 1 {
                self.last_tap = Some((t, self.anchor.0, self.anchor.1));
                return vec![Action::Click(LEFT)];
            }
            return vec![Action::Click(RIGHT)];
        }
        vec![]
    }
    fn cancel(&mut self) -> Vec<Action> {
        let mut out = vec![];
        if self.dragging {
            out.push(Action::Release);
        }
        if self.count == 2 && self.moved {
            out.push(Action::Stop);
        }
        *self = Self::default();
        out
    }
}
struct State {
    core: WlCompositor,
    surface: WlSurface,
    buffer: WlBuffer,
    viewport: WpViewport,
    pointer: Pointer,
    screen: (i32, i32),
    left: bool,
    area: (i32, i32),
    x: f64,
    y: f64,
    pad: Pad,
    exit: bool,
}
impl State {
    fn point(&self, t: u32, q: &QueueHandle<Self>) {
        let (w, h) = self.area;
        let (x, y) = (self.x.round() as i32, self.y.round() as i32);
        // Keep the cursor's hotspot on the target app. Existing touch sequences
        // stay on this surface until up. All requests share one ordered queue.
        let region = self.core.create_region(q, ());
        region.add(0, 0, w, h);
        region.subtract(x - 3, y - 3, 7, 7);
        self.surface.set_input_region(Some(&region));
        self.surface.commit();
        region.destroy();
        let left = if self.left {
            (self.screen.0 - w).max(0)
        } else {
            0
        };
        self.pointer.motion_absolute(
            t,
            (x + left) as u32,
            y as u32,
            self.screen.0 as u32,
            self.screen.1 as u32,
        );
        self.pointer.frame();
    }
    fn emit(&mut self, actions: Vec<Action>, t: u32, q: &QueueHandle<Self>) {
        use Action::*;
        for action in actions {
            match action {
                Move(dx, dy) => {
                    self.x = (self.x + dx).clamp(1., (self.area.0 - 2).max(1) as f64);
                    self.y = (self.y + dy).clamp(1., (self.area.1 - 2).max(1) as f64);
                    self.point(t, q);
                }
                Click(code) => {
                    self.point(t, q);
                    self.pointer.button(t, code, ButtonState::Pressed);
                    self.pointer.frame();
                    self.pointer.button(t, code, ButtonState::Released);
                }
                Press => {
                    self.point(t, q);
                    self.pointer.button(t, LEFT, ButtonState::Pressed);
                }
                Release => self.pointer.button(t, LEFT, ButtonState::Released),
                Scroll(dy) => {
                    self.point(t, q);
                    self.pointer.axis_source(AxisSource::Wheel);
                    self.pointer
                        .axis_discrete(t, Axis::VerticalScroll, dy as f64 * 15., dy);
                }
                Stop => self.point(t, q),
                Exit => self.exit = true,
            }
            self.pointer.frame();
        }
    }
}
impl Dispatch<WlTouch, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        let (actions, time) = match event {
            wl_touch::Event::Down { id, x, y, time, .. } => (s.pad.down(id, x, y, time), time),
            wl_touch::Event::Motion { id, x, y, time, .. } => (s.pad.motion(id, x, y, time), time),
            wl_touch::Event::Up { id, time, .. } => (s.pad.up(id, time), time),
            wl_touch::Event::Cancel => (s.pad.cancel(), s.pad.last),
            _ => return,
        };
        s.emit(actions, time, q);
    }
}
impl Dispatch<Panel, ()> for State {
    fn event(
        s: &mut Self,
        panel: &Panel,
        event: layer::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match event {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                panel.ack_configure(serial);
                let (w, h) = (width as i32, height as i32);
                if w < 20 || h < 20 {
                    s.exit = true;
                    return;
                }
                let actions = s.pad.cancel();
                s.emit(actions, 0, q);
                if s.area == (0, 0) {
                    (s.x, s.y) = ((w / 2) as f64, (h / 2) as f64);
                }
                s.area = (w, h);
                s.x = s.x.min((w - 2) as f64);
                s.y = s.y.min((h - 2) as f64);
                s.viewport.set_destination(w, h);
                s.surface.attach(Some(&s.buffer), 0, 0);
                s.surface.damage(0, 0, w, h);
                s.point(0, q);
            }
            layer::Event::Closed => s.exit = true,
            _ => {}
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlRegion);
delegate_noop!(State: ignore Pixel);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore Manager);
delegate_noop!(State: ignore Pointer);
delegate_noop!(State: ignore Shell);

fn run(
    cancel: UnixStream,
    screen: (i32, i32),
    left: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let seat = globals.bind::<WlSeat, _, _>(&q, 1..=5, ())?;
    let _touch = seat.get_touch(&q, ());
    let core = globals.bind::<WlCompositor, _, _>(&q, 1..=4, ())?;
    let shell = globals.bind::<Shell, _, _>(&q, 1..=3, ())?;
    let manager = globals.bind::<Manager, _, _>(&q, 1..=2, ())?;
    let pixel = globals.bind::<Pixel, _, _>(&q, 1..=1, ())?;
    let view = globals.bind::<WpViewporter, _, _>(&q, 1..=1, ())?;
    let surface = core.create_surface(&q, ());
    let viewport = view.get_viewport(&surface, &q, ());
    let buffer = pixel.create_u32_rgba_buffer(0, 0, 0, 0, &q, ());
    let pointer = manager.create_virtual_pointer(Some(&seat), &q, ());
    let panel =
        shell.get_layer_surface(&surface, None, Layer::Top, "clover-touchpad".into(), &q, ());
    panel.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    panel.set_size(0, 0);
    panel.set_exclusive_zone(0);
    surface.commit();
    let mut s = State {
        core,
        surface,
        buffer,
        viewport,
        pointer,
        screen,
        left,
        area: (0, 0),
        x: 0.,
        y: 0.,
        pad: Pad::default(),
        exit: false,
    };
    while !s.exit {
        queue.dispatch_pending(&mut s)?;
        if s.exit {
            break;
        }
        conn.flush()?;
        let Some(read) = conn.prepare_read() else {
            continue;
        };
        let mut fds = [conn.as_fd().as_raw_fd(), cancel.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // Both descriptors are borrowed until the blocking call returns.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        if fds[1].revents != 0 {
            break;
        }
        read.read()?;
    }
    let actions = s.pad.cancel();
    s.emit(actions, 0, &q);
    s.pointer.destroy();
    panel.destroy();
    s.surface.destroy();
    conn.flush()?;
    Ok(())
}
pub fn start(
    width: i32,
    height: i32,
    left: bool,
    done: impl FnOnce(bool) + 'static,
) -> std::io::Result<UnixStream> {
    let (sender, receiver) = async_channel::bounded(1);
    let (stop, cancel) = UnixStream::pair()?;
    std::thread::Builder::new()
        .name("touchpad".into())
        .spawn(move || {
            let _ = sender.try_send(run(cancel, (width, height), left).is_ok());
        })?;
    crate::spawn(async move {
        done(receiver.recv().await.unwrap_or(false));
    });
    Ok(stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jitter_double_drag_and_cancel() {
        let mut pad = Pad::default();
        pad.down(1, 0., 0., 0);
        assert!(pad.motion(1, 2., 3., 12).is_empty());
        assert_eq!(pad.up(1, 115), [Action::Click(LEFT)]);
        pad.down(2, 1., 0., 200);
        assert!(matches!(
            &pad.motion(2, 11., 0., 250)[..],
            [Action::Press, Action::Move(_, _)]
        ));
        assert_eq!(pad.cancel(), [Action::Release]);
        assert!(pad.up(2, 270).is_empty());
    }
    #[test]
    fn two_fingers_scroll_or_right_click_and_three_escape() {
        let mut pad = Pad::default();
        for t in [0, 500, 900] {
            pad.down(0, 100., 100., t);
            pad.down(1, 150., 100., t + 12);
            if t == 900 {
                assert_eq!(pad.down(2, 200., 100., t + 21), [Action::Exit]);
                break;
            }
            if t == 500 {
                assert_eq!(pad.motion(1, 150., 150., t + 45), [Action::Scroll(-1)]);
            }
            assert!(pad.up(1, t + 110).is_empty());
            assert_eq!(
                pad.up(0, t + 135),
                [if t == 0 {
                    Action::Click(RIGHT)
                } else {
                    Action::Stop
                }]
            );
        }
    }
}
