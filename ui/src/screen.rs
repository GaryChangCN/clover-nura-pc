//! Monitor only the internal panel, on the Dock's existing Wayland queue.
//! DPMS leaves the output, touch mapping and desktop geometry intact.
use super::{Connection, Dispatch, QueueHandle, State, WlSeat};
use std::time::{Duration, Instant};
use wayland_client::{delegate_noop, globals::GlobalList, protocol::wl_output, WEnum};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self as idle, ExtIdleNotificationV1 as Timer},
    ext_idle_notifier_v1::ExtIdleNotifierV1 as Notifier,
};
use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1 as Manager,
    zwlr_output_power_v1::{self as power, Mode, ZwlrOutputPowerV1 as Panel},
};
delegate_noop!(State: ignore Notifier);
delegate_noop!(State: ignore Manager);

pub const DELAYS: [u32; 5] = [30, 60, 180, 300, 0];
pub fn delay() -> u32 {
    crate::read(crate::config("idle-seconds"))
        .parse()
        .ok()
        .filter(|s| DELAYS.contains(s))
        .unwrap_or(180)
}

#[derive(Default)]
pub(super) struct Screen {
    manager: Option<Manager>,
    panel: Option<Panel>,
    on: Option<bool>,
    notifier: Option<Notifier>,
    timer: Option<Timer>,
    auto_off: bool,
    resumed: Option<Instant>,
}

impl Screen {
    pub(super) fn new(globals: &GlobalList, q: &QueueHandle<State>, seat: &WlSeat) -> Self {
        let mut s = Self {
            manager: globals.bind(q, 1..=1, ()).ok(),
            notifier: globals.bind(q, 1..=1, ()).ok(),
            ..Self::default()
        };
        // wl_output.name is available from version 4. Never blank an arbitrary monitor.
        let registry = globals.registry();
        globals.contents().with_list(|list| {
            for g in list
                .iter()
                .filter(|g| g.interface == "wl_output" && g.version >= 4)
            {
                registry.bind::<wl_output::WlOutput, _, _>(g.name, 4, q, ());
            }
        });
        s.reset(q, seat);
        s
    }
    pub(super) fn reset(&mut self, q: &QueueHandle<State>, seat: &WlSeat) {
        if let Some(old) = self.timer.take() {
            old.destroy();
        }
        self.resume();
        let seconds = delay();
        if let Some(n) = self.notifier.as_ref().filter(|_| seconds != 0) {
            // Honor idle inhibitors, e.g. during video playback.
            self.timer = Some(n.get_idle_notification(seconds * 1000, seat, q, ()));
        }
    }
    fn set(&mut self, on: bool) {
        if let Some(panel) = &self.panel {
            panel.set_mode(if on { Mode::On } else { Mode::Off });
            self.on = Some(on);
        }
    }
    pub(super) fn blank(&mut self) {
        self.auto_off = false;
        self.set(false)
    }
    fn resume(&mut self) {
        if self.auto_off {
            self.auto_off = false;
            self.resumed = Some(Instant::now());
            self.set(true);
        }
    }
    pub(super) fn toggle(&mut self) {
        // A power press can resume an idle seat before labwc sends its release binding.
        if self.on == Some(true)
            && self
                .resumed
                .take()
                .is_some_and(|t| t.elapsed() < Duration::from_millis(900))
        {
            return;
        }
        self.auto_off = false;
        self.set(self.on != Some(true));
    }
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        s: &mut Self,
        out: &wl_output::WlOutput,
        e: wl_output::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = e {
            if name == "DSI-1" {
                if let Some(manager) = &s.screen.manager {
                    s.screen.panel = Some(manager.get_output_power(out, q, ()));
                }
            }
        }
    }
}
impl Dispatch<Panel, ()> for State {
    fn event(
        s: &mut Self,
        panel: &Panel,
        e: power::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            power::Event::Mode {
                mode: WEnum::Value(mode),
            } => {
                s.screen.on = Some(mode == Mode::On);
                if mode == Mode::Off {
                    glib::idle_add_once(crate::camera::pause_preview);
                }
            }
            power::Event::Failed => {
                panel.destroy();
                s.screen.panel = None;
                s.screen.on = None;
                eprintln!("DSI-1 power control unavailable");
            }
            _ => (),
        }
    }
}
impl Dispatch<Timer, ()> for State {
    fn event(
        s: &mut Self,
        timer: &Timer,
        e: idle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let screen = &mut s.screen;
        if screen.timer.as_ref() != Some(timer) {
            return;
        }
        match e {
            idle::Event::Idled if screen.on == Some(true) => {
                screen.auto_off = true;
                screen.set(false);
            }
            idle::Event::Resumed => screen.resume(),
            _ => (),
        }
    }
}
