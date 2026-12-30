use super::*;
use serde_json::{json, Value};
use std::path::Path;
pub struct Settings {
    pub win: gtk::ApplicationWindow,
    nav: Vec<(&'static str, gtk::Button)>,
    page: gtk::Box,
    sidebar: gtk::Box,
    pub note: gtk::Label,
    pub epoch: Cell<u64>,
    pub busy: Cell<bool>,
    pub bt: bluetooth::Blue,
}
type Page = Rc<Settings>;
pub fn row(title: &str, info: &str) -> gtk::Box {
    let line = h(12);
    line.add_css_class("panel");
    let titles = v(2);
    titles.set_valign(gtk::Align::Center);
    titles.append(&stretch(title));
    if !info.is_empty() {
        let sub = stretch(info);
        sub.add_css_class("muted");
        titles.append(&sub)
    }
    line.append(&titles);
    line
}
pub fn heading(title: &str) -> gtk::Box {
    let top = h(10);
    let t = stretch(title);
    t.add_css_class("heading");
    top.append(&t);
    top
}
pub fn primary(title: &str) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("primary");
    b
}
pub fn utility(name: &str) {
    launch_ui(&["utility", name]);
}
pub fn dialog(win: &gtk::ApplicationWindow, title: &str) -> gtk::Dialog {
    let d = gtk::Dialog::builder()
        .transient_for(win)
        .destroy_with_parent(true)
        .modal(true)
        .title(title)
        .default_width(360)
        .build();
    d.add_button("取消", gtk::ResponseType::Cancel);
    pad(&d.content_area(), 16);
    d.content_area().set_spacing(12);
    d
}
pub async fn confirm(win: &gtk::ApplicationWindow, title: &str, detail: &str) -> bool {
    let d = dialog(win, title);
    let text = label(detail);
    text.set_wrap(true);
    text.set_max_width_chars(36);
    d.content_area().append(&text);
    d.add_button("确认", gtk::ResponseType::Ok)
        .add_css_class("primary");
    let ok = d.run_future().await == gtk::ResponseType::Ok;
    d.close();
    ok
}
impl Settings {
    pub fn new(app: &gtk::Application) -> Page {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("设置")
            .default_width(812)
            .default_height(552)
            .build();
        let header = gtk::HeaderBar::new();
        header.set_decoration_layout(Some(":minimize,maximize,close"));
        win.set_titlebar(Some(&header));
        let outer = h(18);
        pad(&outer, 14);
        let side = v(5);
        side.set_hexpand(false);
        side.set_width_request(158);
        outer.append(&side);
        let mut nav = Vec::new();
        for (id, title, symbol) in [
            ("home", "显示与外观", "video-display-symbolic"),
            ("audio", "声音", "audio-volume-high-symbolic"),
            ("voice", "语音输入", "audio-input-microphone-symbolic"),
            (
                "desktop",
                "Dock 与壁纸",
                "preferences-desktop-wallpaper-symbolic",
            ),
            ("bluetooth", "蓝牙", "bluetooth-active-symbolic"),
            ("network", "Wi-Fi", "network-wireless-symbolic"),
            ("mobile", "移动数据", "network-cellular-symbolic"),
            ("system", "应用与语言", "view-grid-symbolic"),
        ] {
            let item = tile(symbol, title, || {});
            side.append(&item);
            nav.push((id, item));
        }
        let spacer = v(0);
        spacer.set_vexpand(true);
        side.append(&spacer);
        side.append(&tile("input-keyboard-symbolic", "屏幕键盘", || {
            launch(&["/usr/local/bin/clover-keyboard"])
        }));
        let body = v(10);
        body.set_hexpand(true);
        outer.append(&body);
        let page = v(12);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&page)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        body.append(&scroll);
        let note = label("");
        note.set_wrap(true);
        note.set_visible(false);
        body.append(&note);
        win.set_child(Some(&outer));
        let s = Rc::new(Self {
            win,
            nav,
            page,
            sidebar: side,
            note,
            epoch: Cell::new(0),
            busy: Cell::new(false),
            bt: Default::default(),
        });
        for &(id, ref b) in &s.nav {
            let weak = Rc::downgrade(&s);
            b.connect_clicked(move |_| {
                if let Some(s) = weak.upgrade() {
                    s.open(id)
                }
            });
        }
        let weak = Rc::downgrade(&s);
        s.win.connect_close_request(move |_| {
            if let Some(s) = weak.upgrade() {
                if s.busy.get() {
                    s.message("操作进行中，请稍候");
                    return glib::Propagation::Stop;
                }
                s.bt.stop();
                s.epoch.set(s.epoch.get() + 1);
                clear(&s.page);
            }
            glib::Propagation::Proceed
        });
        s
    }
    pub fn make_room_for_voice(&self, enabled: bool) {
        self.sidebar.set_margin_start(if enabled { 68 } else { 0 });
    }
    pub fn message(&self, t: &str) {
        self.note.set_text(t);
        self.note.set_visible(!t.is_empty())
    }
    pub fn lock(&self, on: bool) {
        self.busy.set(on);
        self.page.set_sensitive(!on);
        for (_, b) in &self.nav {
            b.set_sensitive(!on)
        }
    }
    pub fn open(self: &Page, id: &str) {
        self.make_room_for_voice(voice::enabled());
        self.win.unminimize();
        self.win.present();
        if self.busy.get() {
            return;
        }
        let name = if self.nav.iter().any(|(i, _)| *i == id) {
            id
        } else {
            "home"
        };
        for (key, btn) in &self.nav {
            if *key == name {
                btn.add_css_class("nav")
            } else {
                btn.remove_css_class("nav")
            }
        }
        self.bt.stop();
        self.epoch.set(self.epoch.get() + 1);
        self.message("");
        clear(&self.page);
        self.page.set_spacing(if name == "voice" { 6 } else { 12 });
        match name {
            "audio" => audio::page(self, &self.page),
            "voice" => voice::page(self, &self.page),
            "desktop" => desktop::page(self, &self.page),
            "bluetooth" => bluetooth::page(self, &self.page),
            "network" => network::page(self, &self.page),
            "mobile" => mobile(self, &self.page),
            "system" => {
                self.page.append(&heading("应用与语言"));
                for (symbol, t, cmd) in [
                    (
                        "folder-symbolic",
                        "默认应用",
                        "lxqt-config-file-associations",
                    ),
                    ("input-mouse-symbolic", "键盘和鼠标", "lxqt-config-input"),
                    (
                        "preferences-desktop-locale-symbolic",
                        "语言与区域",
                        "lxqt-config-locale",
                    ),
                ] {
                    self.page.append(&link(symbol, t, cmd));
                }
            }
            _ => display(self, &self.page),
        }
    }
}
fn link(symbol: &str, title: &str, cmd: &'static str) -> gtk::Button {
    let item = tile(symbol, title, move || utility(cmd));
    item.add_css_class("panel");
    if let Some(line) = item.child().and_downcast::<gtk::Box>() {
        line.append(&icon("go-next-symbolic", 18))
    }
    item
}
pub fn brightness() -> gtk::Box {
    let line = h(8);
    line.add_css_class("panel");
    line.append(&icon("display-brightness-symbolic", 21));
    let dev = Path::new("/sys/class/backlight/backlight");
    let max = read(dev.join("max_brightness"))
        .parse::<f64>()
        .unwrap_or(0.);
    let current = read(dev.join("brightness")).parse::<f64>().unwrap_or(0.);
    let scale = gtk::Scale::with_range(Horizontal, 3., 100., 1.);
    scale.set_hexpand(true);
    scale.set_draw_value(false);
    scale.set_sensitive(max > 0.);
    scale.set_value(100. * current / max.max(1.));
    scale.set_tooltip_text(Some("亮度"));
    let text = label(&format!("{:.0}%", scale.value()));
    text.set_width_chars(5);
    text.set_xalign(1.);
    let revision = Rc::new(Cell::new(0));
    line.append(&scale);
    line.append(&text);
    scale.connect_value_changed(move |slider| {
        text.set_label(&format!("{:.0}%", slider.value()));
        let n = revision.get() + 1;
        revision.set(n);
        let rev = revision.clone();
        let val = (slider.value() * max / 100.).round() as u32;
        later(100, move || {
            if rev.get() == n {
                spawn(async move {
                    if set_brightness(val).await.is_err() {
                        launch(&["notify-send", "亮度", "无法更新屏幕亮度"])
                    }
                })
            }
        });
    });
    line
}
pub(crate) async fn set_brightness(level: u32) -> Result<(), glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::System).await?;
    let dest = Some("org.freedesktop.login1");
    let seat = bus
        .call_future(
            dest,
            "/org/freedesktop/login1/seat/seat0",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.freedesktop.login1.Seat", "ActiveSession").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1500,
        )
        .await?;
    let path = seat.child_get::<glib::Variant>(0).child_value(1);
    bus.call_future(
        dest,
        path.str().unwrap(),
        "org.freedesktop.login1.Session",
        "SetBrightness",
        Some(&("backlight", "backlight", level).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        1500,
    )
    .await?;
    Ok(())
}
fn display(s: &Page, page: &gtk::Box) {
    let top = heading("显示");
    let size = label("");
    size.add_css_class("muted");
    top.append(&size);
    let rotate = gtk::Button::with_label("已锁定");
    top.append(&rotate);
    page.append(&top);
    page.append(&brightness());
    let line = row("自动息屏", "短按电源键可息屏或点亮");
    let times = wayland::screen::DELAYS;
    let delay = gtk::DropDown::from_strings(&["30 秒", "1 分钟", "3 分钟", "5 分钟", "永不"]);
    let current = wayland::screen::delay();
    delay.set_selected(times.iter().position(|v| *v == current).unwrap_or(2) as u32);
    let owner = Rc::downgrade(s);
    delay.connect_selected_notify(move |choice| {
        let Some(seconds) = times.get(choice.selected() as usize) else {
            return;
        };
        let file = config("idle-seconds");
        if std::fs::create_dir_all(file.parent().unwrap()).is_ok()
            && glib::file_set_contents(&file, seconds.to_string().as_bytes()).is_ok()
        {
            launch_ui(&["idle-timeout"]);
        } else if let Some(s) = owner.upgrade() {
            s.message("无法保存息屏时间")
        }
    });
    line.append(&delay);
    line.append(&button("立即息屏", || launch_ui(&["blank"])));
    page.append(&line);
    let dim_row = row(
        "空闲时调暗",
        "电池供电时，在自动息屏前降低亮度，触控或按键后恢复",
    );
    let dim = gtk::Switch::new();
    dim.set_valign(gtk::Align::Center);
    dim.set_active(wayland::screen::dim_enabled());
    dim.set_sensitive(current != 0);
    let weak = dim.downgrade();
    delay.connect_selected_notify(move |choice| {
        if let Some(dim) = weak.upgrade() {
            dim.set_sensitive(choice.selected() < times.len() as u32 - 1);
        }
    });
    let owner = Rc::downgrade(s);
    dim.connect_state_set(move |_, enabled| {
        let file = config("idle-dim");
        let value = if enabled { "on" } else { "off" };
        if std::fs::create_dir_all(file.parent().unwrap()).is_ok()
            && glib::file_set_contents(&file, value.as_bytes()).is_ok()
        {
            launch_ui(&["idle-timeout"]);
            glib::Propagation::Proceed
        } else {
            if let Some(s) = owner.upgrade() {
                s.message("无法保存亮度偏好");
            }
            glib::Propagation::Stop
        }
    });
    dim_row.append(&dim);
    page.append(&dim_row);
    let mut controls = vec![("transform", "toggle", rotate.clone())];
    for (title, key, choices) in [
        (
            "方向",
            "transform",
            vec![
                ("横屏", "90"),
                ("竖屏", "normal"),
                ("反向横屏", "270"),
                ("反向竖屏", "180"),
            ],
        ),
        (
            "缩放",
            "scale",
            vec![("125%", "1.25"), ("150%", "1.5"), ("175%", "1.75")],
        ),
    ] {
        let line = row(title, "");
        for (name, val) in choices {
            let b = gtk::Button::with_label(name);
            line.append(&b);
            controls.push((key, val, b))
        }
        page.append(&line);
    }
    page.append(&link(
        "applications-graphics-symbolic",
        "外观",
        "lxqt-config-appearance",
    ));
    let refs = controls
        .iter()
        .map(|(k, v, b)| (*k, *v, b.downgrade()))
        .collect::<Vec<_>>();
    let epoch = s.epoch.get();
    let weak = Rc::downgrade(s);
    let update = Rc::new(move |cmd: Vec<&'static str>| {
        let Some(s) = weak.upgrade() else { return };
        let controls = refs.clone();
        let size = size.clone();
        for (_, _, b) in &controls {
            if let Some(btn) = b.upgrade() {
                btn.set_sensitive(false)
            }
        }
        spawn(async move {
            let state = gio::spawn_blocking(move || -> Option<Value> {
                if !cmd.is_empty()
                    && !std::process::Command::new("timeout")
                        .arg("6")
                        .args(cmd)
                        .status()
                        .ok()?
                        .success()
                {
                    return None;
                }
                let data = std::process::Command::new("wlr-randr")
                    .arg("--json")
                    .output()
                    .ok()?;
                let json: Value = serde_json::from_slice(&data.stdout).ok()?;
                json.as_array()?
                    .iter()
                    .find(|o| o["name"] == "DSI-1")
                    .cloned()
            })
            .await
            .ok()
            .flatten();
            if epoch != s.epoch.get() {
                return;
            }
            s.message(if state.is_some() {
                ""
            } else {
                "无法读取显示设置，请重试"
            });
            let info = state.unwrap_or(Value::Null);
            let transform = info["transform"].as_str().unwrap_or("");
            if let Some(m) = info["modes"]
                .as_array()
                .and_then(|m| m.iter().find(|v| v["current"] == true))
            {
                let (mut w, mut h) = (&m["width"], &m["height"]);
                if matches!(transform, "90" | "270") {
                    std::mem::swap(&mut w, &mut h)
                }
                size.set_label(&format!("{w} × {h}"));
            }
            for (key, val, b) in controls {
                if let Some(b) = b.upgrade() {
                    b.set_sensitive(true);
                    selected(
                        &b,
                        if val == "toggle" {
                            let auto = read(config("orientation")) == "auto";
                            b.set_label(if auto { "自动旋转" } else { "已锁定" });
                            auto
                        } else if key == "scale" {
                            info["scale"].as_f64() == val.parse::<f64>().ok()
                        } else {
                            val == transform
                        },
                    )
                }
            }
        })
    });
    for (key, val, b) in controls {
        let change = update.clone();
        b.connect_clicked(move |_| {
            change(if key == "scale" {
                vec!["wlr-randr", "--output", "DSI-1", "--scale", val]
            } else {
                vec!["/usr/local/bin/clover-rotate", val]
            });
        });
    }
    update(vec![]);
    let weak = Rc::downgrade(s);
    let id = s.win.connect_is_active_notify(move |w| {
        if w.is_active() {
            if let Some(s) = weak.upgrade() {
                if s.epoch.get() == epoch {
                    update(vec![])
                }
            }
        }
    });
    let win = s.win.downgrade();
    let handler = RefCell::new(Some(id));
    rotate.connect_destroy(move |_| {
        if let (Some(w), Some(id)) = (win.upgrade(), handler.take()) {
            w.disconnect(id)
        }
    });
}
fn mobile(s: &Page, page: &gtk::Box) {
    let top = heading("移动数据");
    let state = label("");
    top.append(&state);
    let toggle = primary("开启移动数据");
    top.append(&toggle);
    page.append(&top);
    let usage = label("");
    let net = label("");
    for (title, value) in [("当前上网方式", &net), ("本次连接", &usage)] {
        let line = row(title, "");
        line.set_height_request(58);
        line.append(value);
        page.append(&line)
    }
    let prefs: Value = serde_json::from_str(&read(config("mobile.json"))).unwrap_or_default();
    let metered = gtk::Switch::new();
    let prefer = gtk::Switch::new();
    for (name, t, desc, def, item) in [
        ("metered", "按流量计费", "提醒应用节省流量", true, &metered),
        (
            "prefer_lte",
            "优先使用 4G",
            "连接 Wi-Fi 时仍优先使用移动数据",
            false,
            &prefer,
        ),
    ] {
        item.set_active(prefs[name].as_bool().unwrap_or(def));
        item.set_valign(gtk::Align::Center);
        let line = row(t, desc);
        line.append(item);
        page.append(&line);
    }
    for item in [&metered, &prefer] {
        let (a, b) = (metered.downgrade(), prefer.downgrade());
        let weak = Rc::downgrade(s);
        item.connect_active_notify(move |_| {
            if let (Some(a), Some(b), Some(s)) = (a.upgrade(), b.upgrade(), weak.upgrade()) {
                let path = config("mobile.json");
                let tmp = path.with_extension("new");
                let json = json!({"metered":a.is_active(),"prefer_lte":b.is_active()});
                if std::fs::create_dir_all(path.parent().unwrap())
                    .and_then(|_| std::fs::write(&tmp, json.to_string()))
                    .and_then(|_| std::fs::rename(tmp, path))
                    .is_err()
                {
                    s.message("无法保存偏好")
                } else {
                    s.message("偏好在下次连接时生效")
                }
            }
        });
    }
    let weak = Rc::downgrade(s);
    toggle.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        if s.busy.get() {
            return;
        }
        s.lock(true);
        let charge = metered.is_active();
        let first = prefer.is_active();
        spawn(async move {
            let on = Path::new("/sys/class/net/clover4g").exists();
            if !confirm(
                &s.win,
                if on { "断开 4G？" } else { "连接 4G？" },
                if on {
                    "将结束本次数据连接，基带仍可驻网。需要管理员验证。"
                } else {
                    "将使用 SIM 卡流量，仅在非漫游时连接。需要管理员验证。"
                },
            )
            .await
            {
                s.lock(false);
                return;
            }
            if Path::new("/sys/class/net/clover4g").exists() != on {
                s.lock(false);
                s.message("连接状态已变化，请重新确认");
                return;
            }
            let mut cmd = vec![
                "/usr/bin/pkexec",
                "--disable-internal-agent",
                "/usr/local/sbin/clover-lte",
                if on { "off" } else { "on" },
            ];
            if !on && !charge {
                cmd.push("--unmetered")
            }
            if !on && first {
                cmd.push("--prefer-lte")
            }
            s.message(if on {
                "正在关闭移动数据…"
            } else {
                "正在开启移动数据…"
            });
            let code = gio::spawn_blocking(move || {
                std::process::Command::new(cmd[0])
                    .args(&cmd[1..])
                    .status()
                    .ok()?
                    .code()
            })
            .await
            .ok()
            .flatten();
            s.lock(false);
            let active = Path::new("/sys/class/net/clover4g").exists();
            s.message(match code {
                Some(0) if active != on => "",
                Some(126) => "已取消验证",
                Some(127) => "管理员验证失败，请检查本机权限",
                _ if on => "未确认断开，请检查移动数据状态",
                _ => "连接失败，请检查 SIM 卡、信号和漫游状态",
            });
        })
    });
    let refresh = move || {
        let path = Path::new("/sys/class/net/clover4g");
        let on = path.exists();
        let ready = Path::new("/sys/class/net/rmnet_ipa0").exists()
            && Path::new("/usr/local/sbin/clover-lte").exists();
        toggle.set_sensitive(on || ready);
        toggle.set_label(if on {
            "关闭移动数据"
        } else {
            "开启移动数据"
        });
        state.set_label(if on {
            "4G 已连接"
        } else if !ready {
            "基带尚未就绪"
        } else {
            "已关闭"
        });
        net.set_label(route());
        let bytes = |k: &str| {
            let n = read(path.join(format!("statistics/{k}_bytes")))
                .parse::<f64>()
                .unwrap_or(0.)
                / 1048576.;
            if n >= 1024. {
                format!("{:.2} GiB", n / 1024.)
            } else {
                format!("{n:.1} MiB")
            }
        };
        usage.set_label(&if on {
            format!("下载 {}    上传 {}", bytes("rx"), bytes("tx"))
        } else {
            "—".into()
        });
    };
    refresh();
    let epoch = s.epoch.get();
    let weak = Rc::downgrade(s);
    glib::timeout_add_seconds_local(2, move || {
        if weak.upgrade().is_some_and(|s| s.epoch.get() == epoch) {
            refresh();
            glib::ControlFlow::Continue
        } else {
            glib::ControlFlow::Break
        }
    });
}
