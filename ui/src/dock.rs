use super::*;
use wayland::{Control, Request, Task};
const PINS: [&str; 3] = ["firefox", "pcmanfm-qt", "foot"];
fn key(s: &str) -> String {
    let id = s.to_lowercase();
    match id.as_str() {
        "org.mozilla.firefox" => "firefox".into(),
        "org.kde.pcmanfm-qt" => "pcmanfm-qt".into(),
        "org.clover.messages" => "clover-sms".into(),
        #[cfg(feature = "experimental-voice")]
        "org.clover.phone" => "clover-phone".into(),
        "org.clover.camera" => "clover-camera".into(),
        "org.clover.settings" | "lxqt-config" | "clover-settings" => "clover-settings".into(),
        "footclient" => "foot".into(),
        _ => id,
    }
}
fn app_info(id: &str) -> (&str, &str) {
    match id {
        "firefox" => ("Firefox", "firefox"),
        "foot" => ("终端 · Foot", "utilities-terminal-symbolic"),
        "opencode" => ("OpenCode", "utilities-terminal-symbolic"),
        "alacritty" => ("Alacritty", "utilities-terminal-symbolic"),
        "pcmanfm-qt" => ("文件", "folder"),
        "clover-sms" => ("短信", "mail-unread-symbolic"),
        #[cfg(feature = "experimental-voice")]
        "clover-phone" => ("电话", "call-start-symbolic"),
        "clover-camera" => ("相机", "camera-photo"),
        "clover-settings" => ("设置", "preferences-system-symbolic"),
        "nm-connection-editor" => ("网络连接", "network-wireless"),
        "lxqt-config-appearance" => ("外观", "preferences-desktop-theme"),
        _ => (id, id),
    }
}
fn open(id: &str) {
    match id {
        "firefox" => launch(&[
            "/usr/local/bin/clover-firefox",
            "--new-window",
            "about:newtab",
        ]),
        "pcmanfm-qt" => launch(&["pcmanfm-qt", "-n"]),
        "alacritty" => {
            // Older images may receive the Dock before the patched terminal.
            let local = "/usr/local/bin/alacritty";
            launch(&[if std::path::Path::new(local).is_file() {
                local
            } else {
                "/usr/bin/alacritty"
            }])
        }
        "foot" => launch(&["/usr/bin/foot"]),
        "clover-sms" => launch_ui(&["sms"]),
        #[cfg(feature = "experimental-voice")]
        "clover-phone" => launch_ui(&["phone"]),
        "clover-camera" => launch_ui(&["camera"]),
        "clover-settings" => launch_ui(&["settings"]),
        _ => {
            if let Some(app) = gio::AppInfo::all().into_iter().find(|a| {
                a.id()
                    .is_some_and(|s| key(s.trim_end_matches(".desktop")) == id)
            }) {
                launch_app(&app);
            }
        }
    }
}
fn popup(anchor: &gtk::Button, content: &impl IsA<gtk::Widget>) {
    let side = anchor
        .root()
        .and_downcast::<gtk::Window>()
        .map(|w| w.widget_name())
        .unwrap_or_default();
    let (pos, x, y) = match side.as_str() {
        "left" => (gtk::PositionType::Right, 12, 0),
        "right" => (gtk::PositionType::Left, -12, 0),
        _ => (gtk::PositionType::Top, 0, -12),
    };
    let pop = gtk::Popover::builder()
        .has_arrow(false)
        .position(pos)
        .autohide(true)
        .child(content)
        .build();
    pop.set_parent(anchor);
    let mut offset = (x, y);
    if content.as_ref().has_css_class("app-menu") {
        pop.add_css_class("launcher");
        if let Some(win) = anchor.root().and_downcast::<gtk::ApplicationWindow>() {
            win.set_keyboard_mode(KeyboardMode::Exclusive);
            let weak = win.downgrade();
            pop.connect_closed(move |_| {
                if let Some(win) = weak.upgrade() {
                    win.set_keyboard_mode(KeyboardMode::None);
                }
            });
        }
        // Center the wide launcher on the dock, keeping the other popups
        // attached to their individual buttons.
        if let Some(win) = anchor.root().and_downcast::<gtk::Window>() {
            if let Some(bounds) = anchor.compute_bounds(&win) {
                if pos == gtk::PositionType::Top {
                    offset.0 = (win.width() - bounds.width() as i32) / 2 - bounds.x() as i32;
                } else {
                    offset.1 = (win.height() - bounds.height() as i32) / 2 - bounds.y() as i32;
                }
            }
        }
    }
    pop.set_offset(offset.0, offset.1);
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || {
            if p.parent().is_some() {
                p.unparent()
            }
        });
    });
    pop.popup();
}
fn dismiss(w: &gtk::Button) {
    if let Some(p) = w
        .ancestor(gtk::Popover::static_type())
        .and_downcast::<gtk::Popover>()
    {
        p.popdown()
    }
}
fn action(b: &gtk::Button, cb: impl Fn() + 'static) {
    b.connect_clicked(move |b| {
        dismiss(b);
        cb()
    });
}
pub fn toggle_ime(t: &gtk::Label) {
    launch(&["/usr/local/bin/clover-ime", "toggle"]);
    let t = t.clone();
    later(250, move || mode(&t))
}
pub async fn ime(method: &str) -> Option<glib::Variant> {
    let bus = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    bus.call_future(
        Some("org.fcitx.Fcitx5"),
        "/controller",
        "org.fcitx.Fcitx.Controller1",
        method,
        None,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        500,
    )
    .await
    .ok()
}
pub fn mode(t: &gtk::Label) {
    let t = t.clone();
    spawn(async move {
        let cur = ime("CurrentInputMethod").await;
        t.set_label(match cur.map(|v| v.child_get::<String>(0)).as_deref() {
            Some("rime") => "中",
            Some("keyboard-us") => "英",
            _ => "中/英",
        });
    });
}
use icons::Supply;

fn supply(status: &str, online: &str) -> Supply {
    match (status, online) {
        ("Charging", "1") => Supply::Charging,
        (_, "1") => Supply::External,
        ("Charging", "") => Supply::Charging,
        _ => Supply::Battery,
    }
}

fn battery() -> (String, Supply) {
    let base = std::path::Path::new("/sys/class/power_supply/qcom-battery");
    (
        read(base.join("capacity")),
        supply(
            &read(base.join("status")),
            &read("/sys/class/power_supply/pm660-charger/online"),
        ),
    )
}

fn power_text(level: &str, source: Supply) -> String {
    let suffix = match source {
        Supply::Charging => " 充电中",
        Supply::External => " 已接电源",
        Supply::Battery => "",
    };
    format!("{level}%{suffix}")
}

#[test]
fn distinguish_power_input_from_active_charging() {
    assert_eq!(supply("Full", "1"), Supply::External);
    assert_eq!(supply("Full", "0"), Supply::Battery);
    assert_eq!(supply("Discharging", "1"), Supply::External);
    assert_eq!(supply("Charging", "0"), Supply::Battery);
    assert_eq!(supply("Charging", "1"), Supply::Charging);
    assert_eq!(supply("Charging", ""), Supply::Charging);
    assert_eq!(power_text("98", Supply::External), "98% 已接电源");
}

fn status(b: &gtk::Button) {
    let (pct, source) = battery();
    let side = b.has_css_class("stacked");
    let network = route();
    let state = if side { v(1) } else { h(8) };
    state.set_halign(gtk::Align::Center);
    state.set_valign(gtk::Align::Center);
    let symbol = match network {
        "Wi-Fi" => "network-wireless-symbolic",
        "有线" => "network-wired-symbolic",
        _ => "network-offline-symbolic",
    };
    if network == "4G" {
        let cell = label("4G");
        cell.add_css_class("cellular");
        state.append(&cell);
    } else {
        state.append(&icon(symbol, 18));
    }
    b.set_tooltip_text(Some(&format!("快捷设置 · {network}")));
    if let Ok(level) = pct.parse::<u8>() {
        let power = icons::Art::Power(level, source).widget(24);
        power.set_halign(gtk::Align::Center);
        power.set_valign(gtk::Align::Center);
        state.append(&power);
        b.set_tooltip_text(Some(&format!(
            "快捷设置 · {network} · {}",
            power_text(&pct, source)
        )));
    }
    b.set_child(Some(&state));
}
pub struct Dock {
    mouse: gtk::ToggleButton,
    input: gtk::Box,
    touchpad: RefCell<Option<std::os::unix::net::UnixStream>>,
    generation: Cell<u64>,
    clock: gtk::Label,
    tick: RefCell<Option<glib::SourceId>>,
    sleep_watch: RefCell<Option<gio::SignalSubscription>>,
    ctl: Control,
    volume: audio::VolumeKeys,
    behavior: Rc<shelf::Shelf>,
    keys: Rc<keyboard::Keyboard>,
    voice: voice::Voice,
    tasks: Rc<RefCell<Vec<Task>>>,
    recent: RefCell<Vec<String>>,
    shelf: gtk::Box,
    layout: gtk::CenterBox,
    launchers: gtk::Box,
    tray: gtk::Box,
    buttons: [gtk::Button; 4],
    width: Cell<i32>,
    height: Cell<i32>,
}
impl Dock {
    // One minute-aligned source for both the clock and battery. An off panel
    // needs neither. Recompute the deadline on wake (monotonic time paused).
    fn refresh(self: &Rc<Self>, visible: bool) {
        if let Some(id) = self.tick.take() {
            id.remove();
        }
        if !visible {
            self.mouse.set_active(false);
            return;
        }
        status(&self.buttons[2]);
        let Ok(now) = glib::DateTime::now_local() else {
            return;
        };
        let time = now.format("%H:%M").unwrap();
        if self.behavior.position().side() || self.width.get() < 900 {
            self.clock.set_label(&time);
        } else {
            self.clock.set_markup(&format!(
                "<span weight=\"semibold\">{time}</span>\n<span size=\"small\" foreground=\"#46596e\">{}月{}日</span>",
                now.month(), now.day_of_month()
            ));
        }
        self.clock
            .set_tooltip_text(Some(&now.format("%Y年%m月%d日").unwrap()));
        let ms = (60 - now.second() as u64) * 1000 - now.microsecond() as u64 / 1000 + 30;
        let weak = Rc::downgrade(self);
        self.tick.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(ms),
            move || {
                if let Some(d) = weak.upgrade() {
                    d.tick.take();
                    d.refresh(true);
                }
            },
        )));
    }

    // Uevents only trigger a fresh sysfs read. Keep the minute tick as a
    // fallback when a session cannot bind a kernel multicast socket.
    fn watch_power(self: &Rc<Self>) {
        use std::os::fd::{FromRawFd, OwnedFd};
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                libc::NETLINK_KOBJECT_UEVENT,
            )
        };
        if fd < 0 {
            return;
        }
        let socket = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = libc::AF_NETLINK as _;
        addr.nl_groups = 1;
        if unsafe {
            libc::bind(
                fd,
                (&addr as *const libc::sockaddr_nl).cast(),
                std::mem::size_of_val(&addr) as _,
            )
        } != 0
        {
            return;
        }
        let weak = Rc::downgrade(self);
        let pending = Rc::new(Cell::new(false));
        glib::source::unix_fd_add_local(fd, glib::IOCondition::IN, move |fd, cond| {
            let _keep_alive = &socket;
            if !cond.contains(glib::IOCondition::IN) || weak.strong_count() == 0 {
                return glib::ControlFlow::Break;
            }
            let mut buf = [0u8; 4096];
            let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n > 0
                && buf[..n as usize]
                    .split(|&b| b == 0)
                    .any(|v| v == b"SUBSYSTEM=power_supply")
                && !pending.replace(true)
            {
                let pending = pending.clone();
                let weak = weak.clone();
                later(450, move || {
                    pending.set(false);
                    if let Some(d) = weak.upgrade() {
                        if d.tick.borrow().is_some() {
                            status(&d.buttons[2]);
                        }
                    }
                });
            }
            glib::ControlFlow::Continue
        });
    }

    fn watch_resume(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        spawn(async move {
            let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
                return;
            };
            let Some(d) = weak.upgrade() else { return };
            d.sleep_watch.replace(Some(bus.subscribe_to_signal(
                Some("org.freedesktop.login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForSleep"),
                Some("/org/freedesktop/login1"),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let Some((sleeping,)) = signal.parameters.get::<(bool,)>() else {
                        return;
                    };
                    if let Some(d) = weak.upgrade() {
                        if sleeping {
                            d.keys.cancel();
                            d.voice.cancel();
                            return;
                        }
                        d.ctl.send(Request::Resumed);
                        network::restore();
                        let visible = d.tick.borrow().is_some();
                        d.refresh(visible);
                    }
                },
            )));
        });
    }
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        hotspot::watch();
        network::restore();
        sms::listen();
        voice::startup();
        let (ctl, events) = wayland::start();
        #[cfg(feature = "experimental-voice")]
        phone::listen(ctl.clone());
        let win = layer(app, "clover-dock");
        let shelf = h(4);
        shelf.add_css_class("shelf");
        shelf.add_css_class("dock-bar");
        let layout = gtk::CenterBox::new();
        layout.set_hexpand(true);
        let input = h(0);
        layout.set_start_widget(Some(&input));
        let launchers = h(4);
        let tray = h(2);
        layout.set_center_widget(Some(&launchers));
        layout.set_end_widget(Some(&tray));
        shelf.append(&layout);
        let start = gtk::Button::new();
        start.set_child(Some(&icons::Art::Launcher.widget(31)));
        start.set_tooltip_text(Some("开始 · 全部应用"));
        launchers.append(&start);
        let group = h(4);
        launchers.append(&group);
        let kb = gtk::Button::new();
        kb.set_child(Some(&icon("input-keyboard-symbolic", 21)));
        kb.set_tooltip_text(Some("屏幕键盘 · Super+K"));
        let m = gtk::Label::new(Some("中/英"));
        let keys = keyboard::Keyboard::new(app, ctl.clone(), &kb, &m);
        let weak = Rc::downgrade(&keys);
        kb.connect_clicked(move |_| {
            if let Some(k) = weak.upgrade() {
                k.toggle()
            }
        });
        let mouse = gtk::ToggleButton::new();
        mouse.set_child(Some(&icon("input-mouse-symbolic", 20)));
        mouse.set_tooltip_text(Some("虚拟鼠标 · 三指轻点退出"));
        mouse.add_css_class("mouse-mode");
        mouse.update_property(&[gtk::accessible::Property::Label("虚拟鼠标")]);
        kb.update_property(&[gtk::accessible::Property::Label("屏幕键盘")]);
        let ime = gtk::Button::new();
        m.add_css_class("ime");
        ime.set_child(Some(&m));
        ime.set_tooltip_text(Some("切换输入法 · Ctrl+Space"));
        tray.append(&ime);
        mode(&m);
        let text = m.clone();
        ime.connect_clicked(move |_| toggle_ime(&text));
        if let Some(bus) = app.dbus_connection() {
            tray::register(&bus, move || mode(&m));
        }

        let quick = gtk::Button::new();
        quick.add_css_class("quick-status");
        quick.set_tooltip_text(Some("快捷设置"));
        quick.connect_clicked(quick_panel);
        tray.append(&quick);
        let date = gtk::Button::new();
        let text = gtk::Label::new(None);
        text.add_css_class("clock");
        text.set_justify(gtk::Justification::Center);
        text.set_xalign(0.5);
        date.add_css_class("date-time");
        date.set_tooltip_text(Some("打开日历"));
        date.set_child(Some(&text));
        date.connect_clicked(calendar);
        tray.append(&date);
        win.set_child(Some(&shelf));
        let behavior = shelf::Shelf::new(app, &win, &shelf, &tray);
        let dock = Rc::new(Self {
            mouse,
            input,
            touchpad: Default::default(),
            generation: Cell::new(0),
            clock: text,
            tick: Default::default(),
            sleep_watch: Default::default(),
            volume: audio::VolumeKeys::new(app),
            behavior,
            ctl,
            keys,
            voice: Default::default(),
            tasks: Default::default(),
            recent: Default::default(),
            shelf: group,
            layout,
            launchers,
            tray,
            buttons: [start, kb, quick, date],
            width: Cell::new(800),
            height: Cell::new(800),
        });
        let weak = Rc::downgrade(&dock);
        win.connect_visible_notify(move |_| {
            if let Some(d) = weak.upgrade() {
                d.voice.place(&d.input, d.behavior.visible_preferences());
            }
        });
        let weak = Rc::downgrade(&dock);
        dock.mouse.connect_toggled(move |b| {
            let Some(d) = weak.upgrade() else { return };
            let epoch = d.generation.get().wrapping_add(1);
            d.generation.set(epoch);
            d.touchpad.borrow_mut().take();
            b.set_tooltip_text(Some(if b.is_active() {
                "退出虚拟鼠标 · 也可三指轻点"
            } else {
                "虚拟鼠标 · 三指轻点退出"
            }));
            if !b.is_active() {
                return;
            }
            let weak = Rc::downgrade(&d);
            let result = mouse::start(
                d.width.get(),
                d.height.get(),
                d.behavior.position() == shelf::Position::Left,
                move |ok| {
                    if let Some(d) = weak.upgrade().filter(|d| d.generation.get() == epoch) {
                        d.mouse.set_active(false);
                        if !ok {
                            launch(&[
                                "notify-send",
                                "无法启用虚拟鼠标",
                                "请检查 Wayland 虚拟指针支持",
                            ]);
                        }
                    }
                },
            );
            if let Ok(stop) = result {
                d.touchpad.replace(Some(stop));
            } else {
                b.set_active(false);
            }
        });
        let weak = Rc::downgrade(&dock);
        dock.buttons[0].connect_clicked(move |b| {
            if let Some(d) = weak.upgrade() {
                apps(
                    b,
                    d.width.get(),
                    d.height.get(),
                    d.behavior.position().side(),
                    &d.recent.borrow(),
                );
            }
        });
        let weak = Rc::downgrade(&dock);
        dock.behavior.watch(move || {
            if let Some(d) = weak.upgrade() {
                d.apply_preferences()
            }
        });
        dock.apply_preferences();
        dock.reload_voice();
        let pause = gio::SimpleAction::new("cancel-dictation", None);
        let weak = Rc::downgrade(&dock);
        pause.connect_activate(move |_, _| {
            if let Some(d) = weak.upgrade() {
                d.keys.cancel();
                d.voice.cancel()
            }
        });
        app.add_action(&pause);
        // labwc can deliver frequent keys without loading another GTK process.
        for (name, command, arg) in [
            ("power", "power", ""),
            ("blank", "blank", ""),
            ("keyboard", "keyboard", ""),
            ("volume-up", "volume", "up"),
            ("volume-down", "volume", "down"),
            ("volume-mute", "volume", "mute"),
            ("volume-mic", "volume", "mic"),
        ] {
            let weak = Rc::downgrade(&dock);
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(move |_, _| {
                if let Some(d) = weak.upgrade() {
                    d.action(command, arg);
                }
            });
            app.add_action(&action);
        }
        dock.refresh(true);
        dock.watch_resume();
        dock.watch_power();
        let weak = Rc::downgrade(&dock);
        gio::NetworkMonitor::default().connect_network_changed(move |_, _| {
            if let Some(d) = weak.upgrade().filter(|d| d.tick.borrow().is_some()) {
                status(&d.buttons[2]);
            }
        });
        let weak = Rc::downgrade(&dock);
        spawn(async move {
            while let Ok((tasks, visible)) = events.recv().await {
                let Some(d) = weak.upgrade() else { break };
                if visible != d.tick.borrow().is_some() {
                    d.refresh(visible);
                }
                // labwc can minimize a window without GTK reporting suspended.
                if tasks.iter().any(|t| {
                    t.minimized
                        && key(&t.name) == "clover-camera"
                        && !d
                            .tasks
                            .borrow()
                            .iter()
                            .any(|old| old.id == t.id && old.minimized)
                }) {
                    camera::pause_preview();
                }
                if tasks.iter().find(|t| t.active).map(|t| t.id)
                    != d.tasks.borrow().iter().find(|t| t.active).map(|t| t.id)
                {
                    d.keys.cancel();
                }
                let changed = signature(&tasks) != signature(&d.tasks.borrow());
                if let Some(task) = tasks.iter().find(|t| t.active && !t.minimized) {
                    let id = key(&task.name);
                    let mut recent = d.recent.borrow_mut();
                    if recent.first() != Some(&id) {
                        recent.retain(|old| *old != id);
                        recent.insert(0, id);
                        recent.truncate(8);
                    }
                }
                d.tasks.replace(tasks);
                if changed {
                    d.redraw()
                }
            }
        });
        if let Some(mon) = gtk::gdk::Display::default()
            .unwrap()
            .monitors()
            .item(0)
            .and_downcast::<gtk::gdk::Monitor>()
        {
            let d = dock.clone();
            d.width.set(mon.geometry().width());
            d.height.set(mon.geometry().height());
            d.redraw();
            mon.connect_geometry_notify(move |m| {
                d.mouse.set_active(false);
                d.width.set(m.geometry().width());
                d.height.set(m.geometry().height());
                d.redraw()
            });
        }
        dock
    }
    fn reload_voice(&self) {
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
            self.voice.refresh(
                &app,
                self.ctl.clone(),
                &self.input,
                self.behavior.visible_preferences(),
                &self.buttons[1],
                &self.mouse,
            );
        }
    }
    fn apply_preferences(self: &Rc<Self>) {
        if !self.behavior.configure() {
            return;
        }
        self.mouse.set_active(false);
        let side = self.behavior.position().side();
        self.voice
            .place(&self.input, self.behavior.visible_preferences());
        let axis = if side { Vertical } else { Horizontal };
        self.shelf.set_orientation(axis);
        self.layout.set_orientation(axis);
        self.launchers.set_orientation(axis);
        self.tray.set_orientation(axis);
        self.layout.set_hexpand(!side);
        self.layout.set_vexpand(side);
        let active = self.tick.borrow().is_some();
        let quick = &self.buttons[2];
        if side {
            quick.add_css_class("stacked")
        } else {
            quick.remove_css_class("stacked")
        }
        if active {
            self.refresh(true);
        } else {
            status(quick);
        }
        let px = self.behavior.size().icon();
        let launch = icons::Art::Launcher.widget(px + 2);
        launch.set_halign(gtk::Align::Center);
        launch.set_valign(gtk::Align::Center);
        self.buttons[0].set_child(Some(&launch));
        self.redraw();
    }
    pub fn action(&self, action: &str, arg: &str) {
        if matches!(action, "apps" | "quick" | "calendar" | "reveal") {
            self.behavior.show()
        }
        match action {
            "volume" => self.volume.press(arg),
            "power" => self.ctl.send(Request::Power),
            "blank" => self.ctl.send(Request::Blank),
            "idle-timeout" => self.ctl.send(Request::IdleTimeout),
            "keyboard" => self.keys.toggle(),
            "keyboard-reload" => self.keys.reload(),
            "touch" => self.mouse.set_active(false),
            "mouse" => self.mouse.set_active(true),
            "hotspot-watch" => hotspot::watch(),
            "voice-reload" => self.reload_voice(),
            "apps" => self.buttons[0].emit_clicked(),
            "quick" => self.buttons[2].emit_clicked(),
            "calendar" => self.buttons[3].emit_clicked(),
            "utility"
                if matches!(
                    arg,
                    "lxqt-config-appearance"
                        | "lxqt-config-input"
                        | "lxqt-config-file-associations"
                        | "lxqt-config-locale"
                        | "nm-connection-editor"
                ) =>
            {
                if let Some(t) = self.tasks.borrow().iter().find(|t| key(&t.name) == arg) {
                    self.ctl.send(Request::Focus(t.id))
                } else {
                    launch(&[arg])
                }
            }
            _ => (),
        }
    }
    fn redraw(self: &Rc<Self>) {
        while let Some(c) = self.shelf.first_child() {
            if let Some(p) = c.last_child().and_downcast::<gtk::Popover>() {
                p.unparent()
            }
            self.shelf.remove(&c)
        }
        let clock_width = if !self.behavior.position().side() && self.width.get() >= 900 {
            76
        } else {
            48
        };
        if self.clock.width_request() != clock_width {
            self.clock.set_width_request(clock_width);
            let visible = self.tick.borrow().is_some();
            if visible {
                self.refresh(true);
            }
        }
        let tasks = self.tasks.borrow();
        let mut ids = PINS.map(str::to_string).to_vec();
        for t in tasks.iter() {
            let id = key(&t.name);
            if !ids.contains(&id) {
                ids.push(id)
            }
        }
        let px = self.behavior.size().icon();
        let slot = px + 20;
        let side = self.behavior.position().side();
        let length = if side {
            self.height.get()
        } else {
            self.width.get()
        };
        let limit = task_capacity(length, slot, side);
        let more = ids.len() > limit;
        for id in ids.iter().take(if more { limit - 1 } else { limit }) {
            let (name, symbol) = app_info(id);
            let b = gtk::Button::new();
            if side {
                b.set_height_request(slot)
            } else {
                b.set_width_request(slot)
            }
            b.set_tooltip_text(Some(name));
            // Position the running indicator independently of the icon's center.
            let item = gtk::Overlay::new();
            let image = icons::application(id, symbol, px);
            image.set_halign(gtk::Align::Center);
            image.set_valign(gtk::Align::Center);
            item.set_child(Some(&image));
            let active = tasks
                .iter()
                .any(|t| key(&t.name) == *id && t.active && !t.minimized);
            let n = tasks.iter().filter(|t| key(&t.name) == *id).count();
            if n > 0 {
                let mark = h(0);
                mark.set_can_target(false);
                mark.add_css_class("mark");
                mark.set_halign(gtk::Align::Center);
                mark.set_valign(gtk::Align::End);
                mark.set_margin_bottom(3);
                mark.set_size_request(
                    if active {
                        18
                    } else if n > 1 {
                        10
                    } else {
                        5
                    },
                    3,
                );
                item.add_overlay(&mark);
            }
            if active {
                b.add_css_class("active")
            }
            b.set_child(Some(&item));
            let held = Rc::new(Cell::new(false));
            let long = gtk::GestureLongPress::new();
            let weak = Rc::downgrade(self);
            let target = id.clone();
            let flag = held.clone();
            long.connect_pressed(move |g, _, _| {
                if let (Some(d), Some(b)) =
                    (weak.upgrade(), g.widget().and_downcast::<gtk::Button>())
                {
                    flag.set(true);
                    d.windows(&b, &[target.clone()], true);
                }
            });
            b.add_controller(long);
            let secondary = gtk::GestureClick::new();
            secondary.set_button(3);
            let weak = Rc::downgrade(self);
            let target = id.clone();
            secondary.connect_released(move |g, _, _, _| {
                if let (Some(d), Some(b)) =
                    (weak.upgrade(), g.widget().and_downcast::<gtk::Button>())
                {
                    d.windows(&b, &[target.clone()], true)
                }
            });
            b.add_controller(secondary);
            let weak = Rc::downgrade(self);
            let target = id.clone();
            b.connect_clicked(move |b| {
                if held.replace(false) && b.last_child().and_downcast::<gtk::Popover>().is_some() {
                    return;
                }
                if let Some(d) = weak.upgrade() {
                    d.windows(b, &[target.clone()], false)
                }
            });
            self.shelf.append(&b);
        }
        if more {
            let b = gtk::Button::from_icon_name("view-more-symbolic");
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |b| {
                if let Some(d) = weak.upgrade() {
                    d.windows(b, &ids[limit - 1..], true)
                }
            });
            self.shelf.append(&b);
        }
    }
    fn windows(&self, anchor: &gtk::Button, ids: &[String], menu: bool) {
        let tasks = self.tasks.borrow();
        let wins = tasks
            .iter()
            .filter(|t| ids.contains(&key(&t.name)))
            .collect::<Vec<_>>();
        if !menu {
            match wins.as_slice() {
                [] => return open(&ids[0]),
                [t] => {
                    return self.ctl.send(if t.active && !t.minimized {
                        Request::Minimize(t.id)
                    } else {
                        Request::Focus(t.id)
                    })
                }
                _ => (),
            }
        }
        let list = v(4);
        pad(&list, 6);
        for t in wins {
            let row = h(4);
            let id = t.id;
            let ctl = self.ctl.clone();
            let b = gtk::Button::new();
            let title = stretch(if t.title.is_empty() {
                &t.name
            } else {
                &t.title
            });
            title.set_max_width_chars(28);
            b.set_child(Some(&title));
            action(&b, move || ctl.send(Request::Focus(id)));
            row.append(&b);
            let close = gtk::Button::from_icon_name("window-close-symbolic");
            close.set_tooltip_text(Some("关闭窗口"));
            let ctl = self.ctl.clone();
            action(&close, move || ctl.send(Request::Close(id)));
            row.append(&close);
            list.append(&row)
        }
        if ids.len() == 1 {
            let id = ids[0].clone();
            let add = gtk::Button::with_label(if id == "clover-sms" {
                "打开短信"
            } else if id == "clover-phone" {
                "打开电话"
            } else if id == "clover-settings" {
                "打开设置"
            } else {
                "新建窗口"
            });
            action(&add, move || open(&id));
            list.append(&add);
        }
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .min_content_width(324)
            .max_content_height(300)
            .propagate_natural_height(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        popup(anchor, &scroll);
    }
}
fn task_capacity(length: i32, slot: i32, side: bool) -> usize {
    // Reserve both sides of the centered launcher, including all four
    // input controls, the language toggle, power, clock and hide button.
    let reserved = if side {
        8 * slot + 34
    } else {
        slot + if length < 900 { 432 } else { 488 }
    };
    ((length - reserved) / (slot + 4)).max(1) as usize
}

#[test]
fn dock_fits_portrait_and_landscape() {
    for size in [
        shelf::Size::Compact,
        shelf::Size::Standard,
        shelf::Size::Large,
    ] {
        let slot = size.icon() + 20;
        for side in [false, true] {
            assert!(task_capacity(685, slot, side) >= PINS.len());
            assert!(task_capacity(800, slot, side) >= PINS.len() + 1);
            assert!(task_capacity(1280, slot, side) > task_capacity(800, slot, side));
            assert_eq!(task_capacity(320, slot, side), 1);
        }
    }
}
fn signature(ts: &[Task]) -> Vec<(u32, &str, bool, bool)> {
    ts.iter()
        .map(|t| (t.id, t.name.as_str(), t.active, t.minimized))
        .collect()
}
fn launch_app(app: &gio::AppInfo) {
    let context = gio::AppLaunchContext::new();
    context.unsetenv("GSK_RENDERER");
    if app.launch(&[], Some(&context)).is_err() {
        launch(&["notify-send", "无法打开应用", app.display_name().as_str()])
    }
}
fn calendar(b: &gtk::Button) {
    let card = v(6);
    pad(&card, 8);
    let top = h(4);
    let title = stretch("");
    title.add_css_class("heading");
    top.append(&title);
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_homogeneous(true)
        .build();
    grid.add_css_class("month");
    card.append(&top);
    card.append(&grid);
    let Ok(now) = glib::DateTime::now_local() else {
        return;
    };
    let offset = Rc::new(Cell::new(0));
    let render = Rc::new(move |delta: i32| {
        let next = if delta == 0 { 0 } else { offset.get() + delta };
        let Ok(month) = now
            .add_days(1 - now.day_of_month())
            .and_then(|d| d.add_months(next))
        else {
            return;
        };
        offset.set(next);
        title.set_text(&format!("{} 年 {} 月", month.year(), month.month()));
        while let Some(c) = grid.first_child() {
            grid.remove(&c)
        }
        for (n, day) in ["一", "二", "三", "四", "五", "六", "日"]
            .iter()
            .enumerate()
        {
            let t = gtk::Label::new(Some(day));
            t.add_css_class("muted");
            grid.attach(&t, n as i32, 0, 1, 1);
        }
        let buttons = Rc::new(RefCell::new(Vec::<glib::WeakRef<gtk::Button>>::new()));
        for day in 0..31 {
            let Ok(d) = month.add_days(day) else { break };
            if d.month() != month.month() {
                break;
            }
            let pos = month.day_of_week() - 1 + day;
            let item = gtk::Button::with_label(&(day + 1).to_string());
            if next == 0 && day + 1 == now.day_of_month() {
                item.add_css_class("light")
            }
            let peers = buttons.clone();
            item.connect_clicked(move |b| {
                for k in peers.borrow().iter() {
                    if let Some(k) = k.upgrade() {
                        selected(&k, &k == b)
                    }
                }
            });
            buttons.borrow_mut().push(item.downgrade());
            grid.attach(&item, pos % 7, 1 + pos / 7, 1, 1);
        }
    });
    for (name, delta) in [("今天", 0), ("‹", -1), ("›", 1)] {
        let render = render.clone();
        top.append(&button(name, move || render(delta)))
    }
    render(0);
    popup(b, &card)
}
fn quick_panel(b: &gtk::Button) {
    status(b);
    let card = v(4);
    card.add_css_class("quick-panel");
    card.set_width_request(386);
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();
    pad(&grid, 14);
    let auto = read(config("orientation")) == "auto";
    let network = route();
    for (i, (name, symbol, page, active)) in [
        (
            "Wi-Fi",
            "network-wireless-symbolic",
            "network",
            network == "Wi-Fi",
        ),
        ("蓝牙", "bluetooth-active-symbolic", "bluetooth", false),
        (
            "移动数据",
            "network-cellular-symbolic",
            "mobile",
            network == "4G",
        ),
        (
            if auto { "锁定方向" } else { "自动旋转" },
            "object-rotate-right-symbolic",
            "rotate",
            !auto,
        ),
        (
            "移动热点",
            "network-wireless-hotspot-symbolic",
            "hotspot",
            hotspot::running(),
        ),
        ("息屏", "weather-clear-night-symbolic", "blank", false),
    ]
    .into_iter()
    .enumerate()
    {
        let item = gtk::Button::new();
        let cell = v(4);
        let face = h(0);
        face.add_css_class("quick-tile");
        if active {
            face.add_css_class("on");
        }
        let image = icon(symbol, 22);
        image.set_hexpand(true);
        face.append(&image);
        if !matches!(page, "blank" | "rotate") {
            face.append(&icon("go-next-symbolic", 14));
        }
        cell.append(&face);
        cell.append(&gtk::Label::new(Some(name)));
        item.set_child(Some(&cell));
        action(&item, move || {
            if page == "rotate" {
                launch(&["/usr/local/bin/clover-rotate", "toggle"])
            } else if page == "blank" {
                launch_ui(&["blank"])
            } else {
                launch_ui(&["settings", page])
            }
        });
        grid.attach(&item, i as i32 % 3, i as i32 / 3, 1, 1);
    }
    card.append(&grid);
    card.append(&settings::brightness());
    card.append(&audio::controls(None));
    let bar = h(8);
    bar.add_css_class("menu-footer");
    let details = h(8);
    details.set_hexpand(true);
    bar.append(&details);
    // Keep the open panel in sync with the tray without a second timer.
    fn render_power(details: &gtk::Box) {
        while let Some(child) = details.first_child() {
            details.remove(&child);
        }
        let (pct, source) = battery();
        if let Ok(level) = pct.parse::<u8>() {
            details.append(&icons::Art::Power(level, source).widget(24));
            details.append(&stretch(&power_text(&pct, source)));
        }
    }
    render_power(&details);
    b.connect_closure(
        "notify::child",
        false,
        glib::closure_local!(
            #[watch]
            details,
            move |_: &gtk::Button, _: &glib::ParamSpec| render_power(&details)
        ),
    );
    let sound = gtk::Button::from_icon_name("audio-volume-high-symbolic");
    sound.set_tooltip_text(Some("声音设置"));
    action(&sound, || launch_ui(&["settings", "audio"]));
    bar.append(&sound);
    let prefs = gtk::Button::new();
    prefs.set_child(Some(&icons::Art::Settings.widget(24)));
    prefs.set_tooltip_text(Some("设置"));
    action(&prefs, || launch_ui(&["settings"]));
    bar.append(&prefs);
    let power = power::button();
    bar.append(&power);
    card.append(&bar);
    popup(b, &power::pages(&card, &power))
}
const APP_GAP: i32 = 12;
const APP_ICON: i32 = 48;
const APP_HEIGHT: i32 = 108;

fn app_layout(width: i32, side: bool) -> (i32, i32) {
    let available = (width - if side { 144 } else { 64 }).max(112);
    let columns = ((available + APP_GAP) / (120 + APP_GAP)).clamp(1, 5);
    let cell = ((available - (columns - 1) * APP_GAP) / columns).min(120);
    (columns, cell)
}

fn apps(b: &gtk::Button, width: i32, height: i32, side: bool, recent: &[String]) {
    let (columns, cell) = app_layout(width, side);
    let menu = v(0);
    let search = gtk::SearchEntry::new();
    search.add_css_class("app-search");
    search.set_placeholder_text(Some("搜索应用"));
    pad(&search, 20);
    search.set_margin_bottom(4);
    menu.append(&search);
    let header = h(8);
    header.set_margin_start(24);
    header.set_margin_end(12);
    header.set_margin_top(8);
    let title = stretch("已固定");
    title.add_css_class("heading");
    header.append(&title);
    let more = gtk::Button::with_label("全部应用  ›");
    more.add_css_class("all-apps");
    header.append(&more);
    let close = gtk::Button::from_icon_name("window-close-symbolic");
    close.set_tooltip_text(Some("关闭"));
    close.connect_clicked(dismiss);
    header.append(&close);
    menu.append(&header);
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .row_homogeneous(true)
        .column_spacing(APP_GAP)
        .row_spacing(APP_GAP)
        .build();
    pad(&grid, 12);
    grid.set_halign(gtk::Align::Start);
    grid.set_valign(gtk::Align::Start);
    grid.set_margin_top(4);
    let mut ids = PINS.map(str::to_string).to_vec();
    ids.push("clover-settings".to_string());
    ids.push("clover-camera".to_string());
    ids.push("clover-sms".to_string());
    #[cfg(feature = "experimental-voice")]
    ids.push("clover-phone".to_string());
    let pinned = ids.len();
    let mut all = gio::AppInfo::all();
    all.sort_by_key(|a| a.display_name());
    let mut entries = ids.iter().map(|id| (id.clone(), None)).collect::<Vec<_>>();
    for app in all {
        let Some(s) = app.id() else { continue };
        let id = key(s.trim_end_matches(".desktop"));
        // Hide only the retired bundled launcher on older installations.
        if id == "opencode"
            && app.commandline().is_some_and(|cmd| {
                cmd.to_string_lossy()
                    .contains("/usr/local/bin/opencode --standalone")
            })
        {
            continue;
        }
        if app.should_show()
            && !ids.contains(&id)
            && !matches!(
                id.as_str(),
                "foot-server"
                    | "blueman-manager"
                    | "pcmanfm-qt-desktop-pref"
                    | "fcitx5-configtool"
                    | "clover-lte"
                    | "nm-connection-editor"
            )
        {
            ids.push(id.clone());
            entries.push((id, Some(app)))
        }
    }
    let recent_apps = v(6);
    let recent_title = label("最近使用");
    recent_title.add_css_class("section");
    recent_apps.append(&recent_title);
    let recent_row = h(8);
    recent_row.set_homogeneous(true);
    recent_apps.append(&recent_row);
    recent_apps.add_css_class("recent");
    for id in recent.iter().filter(|s| ids.contains(s)).take(3) {
        let (name, symbol) = app_info(id);
        let row = h(10);
        row.append(&icons::application(id, symbol, 30));
        let title = entries
            .iter()
            .find(|e| &e.0 == id)
            .and_then(|e| e.1.as_ref())
            .map(|a| a.display_name().to_string())
            .unwrap_or_else(|| name.to_string());
        row.append(&stretch(&title));
        let item = gtk::Button::new();
        item.set_child(Some(&row));
        let target = id.clone();
        action(&item, move || open(&target));
        recent_row.append(&item);
    }
    let has_recent = recent_row.first_child().is_some();
    let mut items = Vec::new();
    for (i, (id, app)) in entries.into_iter().enumerate() {
        let (name, symbol) = app_info(&id);
        let title = app
            .as_ref()
            .map(|a| a.display_name().to_string())
            .unwrap_or_else(|| name.to_owned());
        let item = v(8);
        item.set_valign(gtk::Align::Center);
        if let Some(ic) = app.as_ref().and_then(|a| a.icon()) {
            let img = icon(symbol, APP_ICON);
            img.set_from_gicon(&ic);
            item.append(&img)
        } else {
            item.append(&icons::application(&id, symbol, APP_ICON))
        }
        let text = stretch(&title);
        text.set_xalign(0.5);
        text.set_max_width_chars(11);
        item.append(&text);
        let button = gtk::Button::new();
        button.set_child(Some(&item));
        button.set_tooltip_text(Some(&title));
        button.set_size_request(cell, APP_HEIGHT);
        button.add_css_class("app-tile");
        items.push((button.clone(), format!("{title} {id}").to_lowercase()));
        action(&button, move || {
            if let Some(a) = &app {
                launch_app(a);
            } else {
                open(&id)
            }
        });
        if i < pinned {
            grid.attach(&button, i as i32 % columns, i as i32 / columns, 1, 1)
        } else {
            button.set_visible(false);
        }
    }
    let body = v(4);
    body.set_valign(gtk::Align::Start);
    body.append(&grid);
    body.append(&recent_apps);
    recent_apps.set_visible(has_recent);
    let empty = label("没有匹配的应用");
    pad(&empty, 24);
    empty.set_visible(false);
    body.append(&empty);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&body)
        .width_request(columns * cell + (columns - 1) * APP_GAP + 24)
        .height_request((height - 350).clamp(148, 248))
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    menu.append(&scroll);
    let all = Rc::new(Cell::new(false));
    let adjustment = scroll.vadjustment();
    let expanded = all.clone();
    let weak = more.downgrade();
    let items = Rc::new(items);
    let choices = items.clone();
    let render = Rc::new(move |q: &str| {
        let q = q.trim().to_lowercase();
        let Some(more) = weak.upgrade() else { return };
        let show_all = expanded.get() || !q.is_empty();
        title.set_text(if !q.is_empty() {
            "搜索结果"
        } else if show_all {
            "全部应用"
        } else {
            "已固定"
        });
        more.set_label(if show_all {
            "‹  返回"
        } else {
            "全部应用  ›"
        });
        recent_apps.set_visible(has_recent && !show_all);
        let mut n = 0;
        for (i, (item, keywords)) in choices.iter().enumerate() {
            if item.parent().is_some() {
                grid.remove(item);
            }
            let hit = (i < pinned || show_all) && keywords.contains(&q);
            item.set_visible(hit);
            if hit {
                grid.attach(item, n % columns, n / columns, 1, 1);
                n += 1;
            }
        }
        empty.set_visible(n == 0);
        adjustment.set_value(0.);
    });
    render("");
    let refresh = render.clone();
    search.connect_changed(move |s| refresh(&s.text()));
    search.connect_stop_search(move |s| {
        if s.text().is_empty() {
            if let Some(p) = s
                .ancestor(gtk::Popover::static_type())
                .and_downcast::<gtk::Popover>()
            {
                p.popdown();
            }
        } else {
            s.set_text("");
        }
    });
    search.connect_activate(move |s| {
        if s.text().trim().is_empty() {
            return;
        }
        if let Some((item, _)) = items.iter().find(|(item, _)| item.is_visible()) {
            item.emit_clicked();
        }
    });
    let entry = search.downgrade();
    more.connect_clicked(move |_| {
        if let Some(entry) = entry.upgrade() {
            all.set(!all.get() && entry.text().is_empty());
            if !entry.text().is_empty() {
                entry.set_text("");
            } else {
                render("");
            }
            entry.grab_focus();
        }
    });
    let footer = h(10);
    footer.add_css_class("menu-footer");
    footer.append(&icon("computer-symbolic", 22));
    footer.append(&stretch("Clover Nura PC"));
    let power = power::button();
    footer.append(&power);
    menu.append(&footer);
    let pages = power::pages(&menu, &power);
    pages.add_css_class("app-menu");
    popup(b, &pages);
    search.grab_focus();
}

#[test]
fn launcher_fits_tablet_and_narrow_displays() {
    for side in [false, true] {
        assert_eq!(app_layout(1280, side), (5, 120));
        assert!(app_layout(800, side).0 >= 4);
        for width in [360, 480, 600, 720, 800, 1280] {
            let (cols, cell) = app_layout(width, side);
            assert!(cell >= 112);
            assert!(cols * cell + (cols - 1) * APP_GAP + if side { 144 } else { 64 } <= width);
        }
    }
}

#[test]
fn messages_are_separate_from_settings() {
    assert_eq!(key("org.clover.Messages"), "clover-sms");
    assert_ne!(key("org.clover.Messages"), key("org.clover.Settings"));
}
