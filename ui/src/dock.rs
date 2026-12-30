use super::*;
use wayland::{Control, Request, Task};
const PINS: [&str; 3] = ["firefox", "pcmanfm-qt", "alacritty"];
fn key(s: &str) -> String {
    let id = s.to_lowercase();
    match id.as_str() {
        "org.mozilla.firefox" => "firefox".into(),
        "org.kde.pcmanfm-qt" => "pcmanfm-qt".into(),
        "org.clover.camera" => "clover-camera".into(),
        "org.clover.settings" | "lxqt-config" | "clover-settings" => "clover-settings".into(),
        "footclient" => "foot".into(),
        _ => id,
    }
}
fn app_info(id: &str) -> (&str, &str) {
    match id {
        "firefox" => ("Firefox", "firefox"),
        "foot" => ("Foot", "utilities-terminal-symbolic"),
        "opencode" => ("OpenCode", "utilities-terminal-symbolic"),
        "alacritty" => ("终端", "utilities-terminal-symbolic"),
        "pcmanfm-qt" => ("文件", "folder"),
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
        "foot" => launch(&["foot"]),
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
fn battery() -> (String, bool) {
    let base = std::path::Path::new("/sys/class/power_supply/qcom-battery");
    (
        read(base.join("capacity")),
        read(base.join("status")) == "Charging",
    )
}
fn status(b: &gtk::Button) {
    let (pct, charging) = battery();
    let state = if b.has_css_class("stacked") {
        v(1)
    } else {
        h(8)
    };
    state.set_halign(gtk::Align::Center);
    state.set_margin_start(6);
    state.set_margin_end(6);
    state.append(&label(route()));
    if let Ok(level) = pct.parse::<u8>() {
        let power = icons::Art::Power(level, charging || level == 100).widget(25);
        power.set_halign(gtk::Align::Center);
        power.set_valign(gtk::Align::Center);
        state.append(&power);
        b.set_tooltip_text(Some(&format!("快捷设置 · {level}%")));
    }
    b.set_child(Some(&state));
}
pub struct Dock {
    clock: gtk::Label,
    tick: RefCell<Option<glib::SourceId>>,
    sleep_watch: RefCell<Option<gio::SignalSubscription>>,
    ctl: Control,
    volume: audio::VolumeKeys,
    behavior: Rc<shelf::Shelf>,
    keys: Rc<keyboard::Keyboard>,
    voice: voice::Voice,
    tasks: Rc<RefCell<Vec<Task>>>,
    shelf: gtk::Box,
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
            return;
        }
        status(&self.buttons[2]);
        let Ok(now) = glib::DateTime::now_local() else {
            return;
        };
        self.clock.set_label(&now.format("%H:%M").unwrap());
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
                            d.voice.cancel();
                            return;
                        }
                        d.ctl.send(Request::Resumed);
                        let visible = d.tick.borrow().is_some();
                        d.refresh(visible);
                    }
                },
            )));
        });
    }
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let (ctl, events) = wayland::start();
        let win = layer(app, "clover-dock");
        let shelf = h(2);
        shelf.add_css_class("shelf");
        pad(&shelf, 7);
        let start = gtk::Button::new();
        start.set_child(Some(&icons::Art::Launcher.widget(31)));
        start.set_tooltip_text(Some("全部应用"));
        shelf.append(&start);
        shelf.append(&gtk::Separator::new(Vertical));
        let group = h(3);
        shelf.append(&group);
        shelf.append(&gtk::Separator::new(Vertical));
        let kb = gtk::Button::new();
        kb.set_child(Some(&icon("input-keyboard-symbolic", 23)));
        kb.set_tooltip_text(Some("屏幕键盘 · Super+K"));
        shelf.append(&kb);
        let m = gtk::Label::new(Some("中/英"));
        let keys = keyboard::Keyboard::new(app, ctl.clone(), &kb, &m);
        let weak = Rc::downgrade(&keys);
        kb.connect_clicked(move |_| {
            if let Some(k) = weak.upgrade() {
                k.toggle()
            }
        });
        let ime = gtk::Button::new();
        m.add_css_class("ime");
        ime.set_child(Some(&m));
        ime.set_tooltip_text(Some("切换输入法 · Ctrl+Space"));
        shelf.append(&ime);
        mode(&m);
        let text = m.clone();
        ime.connect_clicked(move |_| toggle_ime(&text));
        if let Some(bus) = app.dbus_connection() {
            tray::register(&bus, move || mode(&m));
        }
        let quick = gtk::Button::new();
        quick.set_tooltip_text(Some("快捷设置"));
        quick.connect_clicked(quick_panel);
        shelf.append(&quick);
        let date = gtk::Button::new();
        let text = gtk::Label::new(None);
        text.add_css_class("clock");
        date.set_child(Some(&text));
        date.connect_clicked(calendar);
        shelf.append(&date);
        win.set_child(Some(&shelf));
        let behavior = shelf::Shelf::new(app, &win, &shelf);
        let dock = Rc::new(Self {
            clock: text,
            tick: Default::default(),
            sleep_watch: Default::default(),
            volume: audio::VolumeKeys::new(app),
            behavior,
            ctl,
            keys,
            voice: Default::default(),
            tasks: Default::default(),
            shelf: group,
            buttons: [start, kb, quick, date],
            width: Cell::new(800),
            height: Cell::new(800),
        });
        let weak = Rc::downgrade(&dock);
        dock.buttons[0].connect_clicked(move |b| {
            if let Some(d) = weak.upgrade() {
                apps(
                    b,
                    d.width.get(),
                    d.height.get(),
                    d.behavior.position().side(),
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
                let changed = signature(&tasks) != signature(&d.tasks.borrow());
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
                d.width.set(m.geometry().width());
                d.height.set(m.geometry().height());
                d.redraw()
            });
        }
        dock
    }
    fn reload_voice(&self) {
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
            self.voice
                .refresh(&app, self.ctl.clone(), self.behavior.overlays_left());
        }
    }
    fn apply_preferences(self: &Rc<Self>) {
        if !self.behavior.configure() {
            return;
        }
        let side = self.behavior.position().side();
        self.voice.place(self.behavior.overlays_left());
        self.shelf
            .set_orientation(if side { Vertical } else { Horizontal });
        let quick = &self.buttons[2];
        if side {
            quick.add_css_class("stacked")
        } else {
            quick.remove_css_class("stacked")
        }
        status(quick);
        let px = self.behavior.size().icon();
        self.buttons[0].set_child(Some(&icons::Art::Launcher.widget(px + 1)));
        self.buttons[1].set_child(Some(&icon("input-keyboard-symbolic", px * 3 / 4)));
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
        let limit =
            ((length - if side { 6 * slot + 78 } else { 456 }) / (slot + 4)).max(1) as usize;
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
            let item = v(2);
            item.set_valign(gtk::Align::Center);
            item.append(&icons::application(id, symbol, px));
            let active = tasks
                .iter()
                .any(|t| key(&t.name) == *id && t.active && !t.minimized);
            let n = tasks.iter().filter(|t| key(&t.name) == *id).count();
            let mark = h(0);
            mark.set_halign(gtk::Align::Center);
            mark.set_size_request(
                if active {
                    23
                } else if n > 1 {
                    13
                } else {
                    6
                },
                4,
            );
            if n > 0 {
                mark.add_css_class("mark")
            }
            if active {
                b.add_css_class("active")
            }
            item.append(&mark);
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
            let add = gtk::Button::with_label(if id == "clover-settings" {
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
    let card = v(12);
    pad(&card, 10);
    card.set_width_request(340);
    let bar = h(12);
    let title = stretch(route());
    title.add_css_class("heading");
    bar.append(&title);
    let (pct, charging) = battery();
    bar.append(&label(&format!(
        "{}% {}",
        pct,
        if charging { "充电中" } else { "" }
    )));
    let prefs = gtk::Button::from_icon_name("preferences-system-symbolic");
    prefs.set_tooltip_text(Some("设置"));
    action(&prefs, || launch_ui(&["settings"]));
    bar.append(&prefs);
    let power = power::button();
    bar.append(&power);
    card.append(&bar);
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();
    for (i, (name, symbol, page)) in [
        ("Wi-Fi", "network-wireless-symbolic", "network"),
        ("蓝牙", "bluetooth-active-symbolic", "bluetooth"),
        (
            if read(config("orientation")) == "auto" {
                "锁定方向"
            } else {
                "自动旋转"
            },
            "object-rotate-right-symbolic",
            "rotate",
        ),
        ("移动数据", "network-cellular-symbolic", "mobile"),
        ("声音", "audio-volume-high-symbolic", "audio"),
        ("息屏", "weather-clear-night-symbolic", "blank"),
    ]
    .into_iter()
    .enumerate()
    {
        let item = tile(symbol, name, || {});
        item.add_css_class("tile");
        action(&item, move || {
            if page == "rotate" {
                launch(&["/usr/local/bin/clover-rotate", "toggle"])
            } else if page == "blank" {
                launch_ui(&["blank"])
            } else {
                launch_ui(&["settings", page])
            }
        });
        grid.attach(&item, i as i32 % 2, i as i32 / 2, 1, 1);
    }
    card.append(&grid);
    card.append(&settings::brightness());
    popup(b, &power::pages(&card, &power))
}
const APP_GAP: i32 = 12;
const APP_ICON: i32 = 56;
const APP_HEIGHT: i32 = 124;

fn app_layout(width: i32, side: bool) -> (i32, i32) {
    let available = (width - if side { 144 } else { 64 }).max(112);
    let columns = ((available + APP_GAP) / (120 + APP_GAP)).clamp(1, 4);
    let cell = ((available - (columns - 1) * APP_GAP) / columns).min(144);
    (columns, cell)
}

fn apps(b: &gtk::Button, width: i32, height: i32, side: bool) {
    let (columns, cell) = app_layout(width, side);
    let menu = v(0);
    let header = h(8);
    header.set_margin_start(24);
    header.set_margin_end(12);
    header.set_margin_top(8);
    let title = stretch("全部应用");
    title.add_css_class("heading");
    header.append(&title);
    let power = power::button();
    header.append(&power);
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
    grid.set_margin_top(4);
    let mut ids = PINS.map(str::to_string).to_vec();
    ids.push("clover-settings".to_string());
    ids.push("clover-camera".to_string());
    let mut all = gio::AppInfo::all();
    all.sort_by_key(|a| a.display_name());
    let mut entries = ids.iter().map(|id| (id.clone(), None)).collect::<Vec<_>>();
    for app in all {
        let Some(s) = app.id() else { continue };
        let id = key(s.trim_end_matches(".desktop"));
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
        action(&button, move || {
            if let Some(a) = &app {
                launch_app(a);
            } else {
                open(&id)
            }
        });
        grid.attach(&button, i as i32 % columns, i as i32 / columns, 1, 1)
    }
    let scroll = gtk::ScrolledWindow::builder()
        .child(&grid)
        .max_content_height((height - 220).clamp(APP_HEIGHT + 16, 684))
        .propagate_natural_height(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    menu.append(&scroll);
    let pages = power::pages(&menu, &power);
    pages.add_css_class("app-menu");
    popup(b, &pages)
}

#[test]
fn launcher_fits_tablet_and_narrow_displays() {
    for side in [false, true] {
        for w in [800, 1280] {
            assert_eq!(app_layout(w, side), (4, 144));
        }
        for width in [360, 480, 600, 720, 800, 1280] {
            let (cols, cell) = app_layout(width, side);
            assert!(cell >= 112);
            assert!(cols * cell + (cols - 1) * APP_GAP + if side { 144 } else { 64 } <= width);
        }
    }
}
