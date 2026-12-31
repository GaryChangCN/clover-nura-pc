use super::*;
use icons::Art;
use serde_json::{json, Value};
use std::path::Path;
pub struct Settings {
    pub win: gtk::ApplicationWindow,
    nav: Vec<(&'static str, gtk::Button)>,
    search: gtk::SearchEntry,
    back: gtk::Button,
    history: RefCell<Vec<(&'static str, f64)>>,
    scroll: gtk::ScrolledWindow,
    page: gtk::Box,
    sidebar: gtk::Box,
    voice_left: Cell<bool>,
    dock: Cell<shelf::Preferences>,
    position_watch: Option<gio::FileMonitor>,
    pub note: gtk::Label,
    pub epoch: Cell<u64>,
    pub busy: Cell<bool>,
    pub bt: bluetooth::Blue,
}
type Page = Rc<Settings>;

const CATEGORIES: &[(&str, &str, Art, &str)] = &[
    (
        "home",
        "显示与外观",
        Art::Display,
        "屏幕 亮度 缩放 方向 横屏 竖屏 旋转 息屏 锁定 调暗 电源 分辨率 display",
    ),
    (
        "audio",
        "声音",
        Art::Speaker,
        "音量 扬声器 耳机 麦克风 静音 输出 输入 audio",
    ),
    (
        "voice",
        "键盘与语音",
        Art::Mic,
        "屏幕键盘 九宫格 全键盘 拼音 t9 语音输入 听写 讯飞 azure openai 麦克风 悬浮 voice",
    ),
    (
        "desktop",
        "任务栏与壁纸",
        Art::Wallpaper,
        "背景 桌面 位置 大小 隐藏 dock bing",
    ),
    ("bluetooth", "蓝牙", Art::Bluetooth, "配对 bluetooth"),
    ("network", "Wi-Fi", Art::Wifi, "无线 网络 wifi wlan"),
    (
        "mobile",
        "移动数据",
        Art::Mobile,
        "流量 蜂窝 网络 本机号码 手机号 sim 4g lte",
    ),
    (
        "hotspot",
        "移动热点",
        Art::Hotspot,
        "共享网络 个人热点 热点密码 hotspot tethering",
    ),
    (
        "sms",
        "短信与通话",
        Art::Sms,
        "短消息 通知 电话 语音通话 拨号 本机号码 手机号 sms messages ims volte calls",
    ),
    (
        "system",
        "应用与语言",
        Art::Launcher,
        "默认应用 键盘 鼠标 区域",
    ),
    (
        "about",
        "关于与更新",
        Art::Settings,
        "系统升级 系统更新 版本 开源 官网 项目 许可 clover nura github update",
    ),
];

fn matches_search(title: &str, keywords: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    title.to_lowercase().contains(&query) || keywords.contains(&query)
}

#[test]
fn settings_search_matches_topics_and_aliases() {
    let hits = |q: &str| {
        CATEGORIES
            .iter()
            .filter(|(_, t, _, k)| matches_search(t, k, q))
            .map(|c| c.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(hits("  WiFi "), ["network"]);
    assert_eq!(hits("通话"), ["sms"]);
    assert_eq!(hits("VoLTE"), ["sms"]);
    assert_eq!(hits("麦克风"), ["audio", "voice"]);
    assert_eq!(hits("缩放"), ["home"]);
    assert_eq!(hits(""), CATEGORIES.iter().map(|c| c.0).collect::<Vec<_>>());
    assert!(hits("nosuchtopic").is_empty());
}

fn category(title: &str, art: Art) -> gtk::Button {
    let line = h(12);
    let mark = v(0);
    mark.set_valign(gtk::Align::Center);
    mark.add_css_class("nav-mark");
    line.append(&mark);
    line.append(&art.widget(22));
    line.append(&stretch(title));
    let item = gtk::Button::new();
    item.set_child(Some(&line));
    item.set_tooltip_text(Some(title));
    item.add_css_class("category");
    item
}

fn page_insets(width: i32, screen: i32, voice_left: bool, dock: shelf::Preferences) -> (i32, i32) {
    let gutter = ((width - 1080) / 2).max(0);
    // A pinned side Dock narrows the work area shared by both surfaces.
    // A left overlay instead moves the microphone inwards by 94px.
    let pinned = if dock.position.side() && !dock.hide {
        88
    } else {
        0
    };
    let gap = (screen - pinned - width).max(0) / 2;
    let offset = if dock.position == shelf::Position::Left && dock.hide {
        94
    } else {
        0
    };
    let clearance = if voice_left { 68 + offset - gap } else { 0 };
    (gutter.max(clearance), gutter)
}

#[test]
fn settings_only_reserve_space_at_the_screen_edge() {
    let dock = shelf::Preferences::default();
    assert_eq!(page_insets(840, 1280, true, dock), (0, 0));
    assert_eq!(page_insets(800, 800, false, dock), (0, 0));
    assert_eq!(page_insets(800, 800, true, dock), (68, 0));
    assert_eq!(page_insets(1280, 1280, true, dock), (100, 100));
    let side = shelf::Preferences {
        position: shelf::Position::Left,
        ..dock
    };
    assert_eq!(page_insets(597, 685, true, side), (68, 0));
    assert_eq!(
        page_insets(800, 800, true, shelf::Preferences { hide: true, ..side }),
        (162, 0)
    );
}
pub fn row(title: &str, info: &str) -> gtk::Box {
    let line = h(12);
    line.add_css_class("panel");
    let titles = v(2);
    titles.set_valign(gtk::Align::Center);
    titles.append(&stretch(title));
    if !info.is_empty() {
        let sub = label(info);
        sub.set_wrap(true);
        sub.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        sub.add_css_class("muted");
        titles.append(&sub)
    }
    line.append(&titles);
    line
}
pub fn group() -> gtk::Box {
    let card = v(0);
    card.add_css_class("settings-group");
    card
}
pub fn add_row(group: &gtk::Box, line: &gtk::Box) {
    if group.first_child().is_some() {
        group.append(&gtk::Separator::new(Horizontal));
    }
    group.append(line);
}
pub fn setting(symbol: &str, title: &str, detail: &str) -> gtk::Box {
    let line = row(title, detail);
    let glyph = icon(symbol, 20);
    glyph.add_css_class("setting-icon");
    line.prepend(&glyph);
    line
}
pub fn segments() -> gtk::Box {
    let strip = h(2);
    strip.set_valign(gtk::Align::Center);
    strip.set_homogeneous(true);
    strip.add_css_class("segments");
    strip
}
pub fn section(title: &str) -> gtk::Box {
    let top = h(10);
    let t = stretch(title);
    t.add_css_class("section");
    top.append(&t);
    top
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
            .default_width(944)
            .default_height(660)
            .build();
        win.add_css_class("settings");
        let header = gtk::HeaderBar::new();
        header.set_decoration_layout(Some(":minimize,maximize,close"));
        header.set_title_widget(Some(&h(0)));
        let back = gtk::Button::from_icon_name("go-previous-symbolic");
        back.set_tooltip_text(Some("返回"));
        header.pack_start(&back);
        header.pack_start(&label("设置"));
        win.set_titlebar(Some(&header));
        let outer = h(24);
        pad(&outer, 16);
        outer.set_margin_top(8);
        let side = v(12);
        side.set_hexpand(false);
        side.add_css_class("settings-nav");
        outer.append(&side);
        let device = h(12);
        device.set_margin_start(12);
        device.append(&Art::Settings.widget(42));
        let info = v(0);
        let model = label("小米平板 4");
        model.add_css_class("section");
        info.append(&model);
        let os = label("Clover Nura PC");
        os.add_css_class("muted");
        info.append(&os);
        device.append(&info);
        side.append(&device);
        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("查找设置"));
        search.set_width_chars(8);
        side.append(&search);
        let categories = v(2);
        let nav_scroll = gtk::ScrolledWindow::builder()
            .child(&categories)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        side.append(&nav_scroll);
        let mut nav = Vec::new();
        for &(id, title, art, _) in CATEGORIES {
            let item = category(title, art);
            categories.append(&item);
            nav.push((id, item));
        }
        let empty = label("没有匹配的设置");
        empty.add_css_class("muted");
        empty.set_visible(false);
        categories.append(&empty);

        let body = v(10);
        body.set_hexpand(true);
        outer.append(&body);
        let page = v(10);
        page.add_css_class("settings-page");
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
            search,
            back,
            history: RefCell::new(Vec::new()),
            scroll,
            sidebar: side,
            voice_left: Cell::new(false),
            dock: Cell::new(shelf::Preferences::load()),
            position_watch: gio::File::for_path(glib::user_config_dir().join("clover"))
                .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
                .ok(),
            note,
            epoch: Cell::new(0),
            busy: Cell::new(false),
            bt: Default::default(),
        });
        gtk::prelude::GtkWindowExt::set_focus(&s.win, Some(&s.nav[0].1));
        let weak = Rc::downgrade(&s);
        s.search.connect_changed(move |entry| {
            let Some(s) = weak.upgrade() else { return };
            let mut found = false;
            for ((_, b), (_, title, _, keywords)) in s.nav.iter().zip(CATEGORIES) {
                let hit = matches_search(title, keywords, &entry.text());
                b.set_visible(hit);
                found |= hit;
            }
            empty.set_visible(!found);
        });
        s.search.connect_stop_search(|entry| entry.set_text(""));
        let weak = Rc::downgrade(&s);
        s.search.connect_activate(move |_| {
            let Some(s) = weak.upgrade() else { return };
            if let Some((id, b)) = s.nav.iter().find(|(_, b)| b.is_visible()) {
                b.grab_focus();
                s.open(id);
            }
        });
        let weak = Rc::downgrade(&s);
        s.back.connect_clicked(move |_| {
            let Some(s) = weak.upgrade() else { return };
            if s.busy.get() {
                return;
            }
            s.history.borrow_mut().pop();
            let previous = s.history.borrow_mut().pop();
            if let Some((id, y)) = previous {
                s.open(id);
                let epoch = s.epoch.get();
                let weak = Rc::downgrade(&s);
                s.win.add_tick_callback(move |_, _| {
                    if let Some(s) = weak.upgrade().filter(|s| s.epoch.get() == epoch) {
                        s.scroll.vadjustment().set_value(y);
                    }
                    glib::ControlFlow::Break
                });
            }
        });
        if let Some(watch) = &s.position_watch {
            let weak = Rc::downgrade(&s);
            watch.connect_changed(move |_, file, other, _| {
                if ![Some(file), other].into_iter().flatten().any(|file| {
                    matches!(
                        file.basename().as_deref().and_then(Path::to_str),
                        Some("dock.json" | "voice-position.json")
                    )
                }) {
                    return;
                }
                if let Some(s) = weak.upgrade() {
                    s.dock.set(shelf::Preferences::load());
                    s.make_room_for_voice(voice::floating());
                }
            });
        }
        let weak = Rc::downgrade(&s);
        s.win.connect_realize(move |win| {
            if let Some(surface) = win.surface() {
                let weak = weak.clone();
                surface.connect_layout(move |_, width, _| {
                    if let Some(s) = weak.upgrade() {
                        s.layout(width)
                    }
                });
            }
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
        self.voice_left.set(enabled && voice::at_left_edge());
        self.layout(self.win.width());
    }
    fn layout(&self, width: i32) {
        let Some(surface) = self.win.surface() else {
            return;
        };
        let Some(monitor) =
            gtk::prelude::WidgetExt::display(&self.win).monitor_at_surface(&surface)
        else {
            return;
        };
        let (left, right) = page_insets(
            width,
            monitor.geometry().width(),
            self.voice_left.get(),
            self.dock.get(),
        );
        self.sidebar.set_margin_start(left);
        self.page.set_margin_end(right);
        let available = width - left - right;
        let narrow = available < 700;
        self.sidebar.set_width_request(if narrow {
            50
        } else {
            (available / 4).clamp(184, 236)
        });
        if let Some(device) = self.sidebar.first_child() {
            device.set_visible(!narrow);
        }
        self.search.set_visible(!narrow);
        if narrow && !self.search.text().is_empty() {
            self.search.set_text("");
        }
        for b in self.nav.iter().map(|(_, b)| b.clone()) {
            if let Some(text) = b.child().and_then(|line| line.last_child()) {
                text.set_visible(!narrow)
            }
        }
    }
    pub fn message(&self, t: &str) {
        self.note.set_text(t);
        self.note.set_visible(!t.is_empty())
    }
    pub fn lock(&self, on: bool) {
        self.busy.set(on);
        self.page.set_sensitive(!on);
        self.search.set_sensitive(!on);
        self.back
            .set_sensitive(!on && self.history.borrow().len() > 1);
        for (_, b) in &self.nav {
            b.set_sensitive(!on)
        }
    }
    pub fn open(self: &Page, id: &str) {
        self.make_room_for_voice(voice::floating());
        self.win.unminimize();
        self.win.present();
        if self.busy.get() {
            return;
        }
        let name = self
            .nav
            .iter()
            .find(|(i, _)| *i == id)
            .map_or("home", |(key, _)| *key);
        self.search.set_text("");
        {
            let mut history = self.history.borrow_mut();
            if history.last().map(|(key, _)| *key) != Some(name) {
                if let Some((_, y)) = history.last_mut() {
                    *y = self.scroll.vadjustment().value();
                }
                if history.len() == 32 {
                    history.remove(0);
                }
                history.push((name, 0.));
                self.scroll.vadjustment().set_value(0.);
            }
            self.back.set_sensitive(history.len() > 1);
        }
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
        match name {
            "audio" => audio::page(self, &self.page),
            "voice" => voice::page(self, &self.page),
            "desktop" => desktop::page(self, &self.page),
            "bluetooth" => bluetooth::page(self, &self.page),
            "network" => network::page(self, &self.page),
            "hotspot" => hotspot::page(self, &self.page),
            "sms" => sms::preferences(self, &self.page),
            "mobile" => mobile(self, &self.page),
            "about" => about::page(self, &self.page),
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
    line.append(&icon("display-brightness-symbolic", 20));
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
    let top = heading("显示与外观");
    let size = label("");
    size.add_css_class("muted");
    top.append(&size);
    page.append(&top);
    page.append(&section("亮度与电源"));
    let light = group();
    page.append(&light);
    let slider = brightness();
    slider.set_spacing(12);
    if let Some(icon) = slider.first_child() {
        icon.add_css_class("setting-icon");
    }
    slider.insert_child_after(&label("亮度"), slider.first_child().as_ref());
    add_row(&light, &slider);
    let line = setting(
        "preferences-system-time-symbolic",
        "自动息屏",
        "短按电源键可息屏或点亮",
    );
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
    delay.set_valign(gtk::Align::Center);
    let blank = button("立即息屏", || launch_ui(&["blank"]));
    blank.add_css_class("light");
    line.append(&blank);
    line.append(&delay);
    add_row(&light, &line);
    let dim_row = setting(
        "weather-clear-night-symbolic",
        "空闲时调暗",
        "使用电池时，息屏前降低亮度",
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
    add_row(&light, &dim_row);
    page.append(&section("缩放与布局"));
    let geometry = group();
    page.append(&geometry);
    const SCALES: [&str; 3] = ["1.25", "1.5", "1.75"];
    const ANGLES: [&str; 4] = ["90", "normal", "270", "180"];
    let scale = gtk::DropDown::from_strings(&["125%", "150%", "175%"]);
    let angle = gtk::DropDown::from_strings(&["横屏", "竖屏", "反向横屏", "反向竖屏"]);
    for (control, symbol, title, detail) in [
        (
            &scale,
            "zoom-in-symbolic",
            "缩放",
            "更改文本、应用和其他项目的大小",
        ),
        (
            &angle,
            "object-rotate-right-symbolic",
            "显示方向",
            "手动选择方向后将锁定屏幕",
        ),
    ] {
        let line = setting(symbol, title, detail);
        control.set_valign(gtk::Align::Center);
        control.set_width_request(148);
        line.append(control);
        add_row(&geometry, &line);
    }
    let line = setting("video-display-symbolic", "自动旋转", "");
    let rotate = gtk::Switch::new();
    rotate.set_valign(gtk::Align::Center);
    line.append(&rotate);
    add_row(&geometry, &line);
    page.append(&link(
        "applications-graphics-symbolic",
        "外观",
        "lxqt-config-appearance",
    ));
    let refs = (scale.downgrade(), angle.downgrade(), rotate.downgrade());
    let epoch = s.epoch.get();
    let weak = Rc::downgrade(s);
    let busy = Rc::new(Cell::new(false));
    let applied = Rc::new(Cell::new((
        gtk::INVALID_LIST_POSITION,
        gtk::INVALID_LIST_POSITION,
        false,
    )));
    let current = applied.clone();
    let update = Rc::new(move |cmd: Vec<&'static str>| {
        let Some(s) = weak.upgrade() else { return };
        if busy.replace(true) {
            return;
        }
        let (Some(scale), Some(angle), Some(rotate)) =
            (refs.0.upgrade(), refs.1.upgrade(), refs.2.upgrade())
        else {
            return;
        };
        let busy = busy.clone();
        let current = current.clone();
        let size = size.clone();
        scale.set_sensitive(false);
        angle.set_sensitive(false);
        rotate.set_sensitive(false);
        spawn(async move {
            let state = gio::spawn_blocking(move || -> Option<(Value, bool)> {
                let success = cmd.is_empty()
                    || std::process::Command::new("timeout")
                        .arg("6")
                        .args(cmd)
                        .status()
                        .is_ok_and(|status| status.success());
                let data = std::process::Command::new("wlr-randr")
                    .arg("--json")
                    .output()
                    .ok()?;
                let json: Value = serde_json::from_slice(&data.stdout).ok()?;
                json.as_array()?
                    .iter()
                    .find(|o| o["name"] == "DSI-1")
                    .map(|o| (o.clone(), success))
            })
            .await
            .ok()
            .flatten();
            if epoch != s.epoch.get() {
                return;
            }
            let (info, success) = state.unwrap_or_default();
            s.message(if info.is_null() {
                "无法读取显示设置，请重试"
            } else if !success {
                "更改未生效，请重试"
            } else {
                ""
            });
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
            let index = |i: Option<usize>| i.map_or(gtk::INVALID_LIST_POSITION, |n| n as u32);
            let scale_index = index(
                SCALES
                    .iter()
                    .position(|v| info["scale"].as_f64() == v.parse::<f64>().ok()),
            );
            let angle_index = index(ANGLES.iter().position(|v| *v == transform));
            let auto = read(config("orientation")) == "auto";
            current.set((scale_index, angle_index, auto));
            scale.set_selected(scale_index);
            angle.set_selected(angle_index);
            rotate.set_active(auto);
            scale.set_sensitive(true);
            angle.set_sensitive(true);
            rotate.set_sensitive(true);
            busy.set(false);
        })
    });
    let change = update.clone();
    let current = applied.clone();
    scale.connect_selected_notify(move |choice| {
        if choice.selected() == current.get().0 {
            return;
        }
        if let Some(&val) = SCALES.get(choice.selected() as usize) {
            change(vec!["wlr-randr", "--output", "DSI-1", "--scale", val]);
        }
    });
    let change = update.clone();
    let current = applied.clone();
    angle.connect_selected_notify(move |choice| {
        if choice.selected() == current.get().1 {
            return;
        }
        if let Some(&val) = ANGLES.get(choice.selected() as usize) {
            change(vec!["/usr/local/bin/clover-rotate", val]);
        }
    });
    let change = update.clone();
    rotate.connect_active_notify(move |switch| {
        if switch.is_active() == applied.get().2 {
            return;
        }
        change(vec![
            "/usr/local/bin/clover-rotate",
            if switch.is_active() { "auto" } else { "lock" },
        ]);
    });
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
    let overview = group();
    page.append(&overview);
    for (title, value) in [("当前上网方式", &net), ("本次连接", &usage)] {
        let line = row(title, "");
        line.append(value);
        add_row(&overview, &line)
    }
    sms::number_row(&overview);
    sms::mode_row(s, &overview, "mobile");
    let prefs: Value = serde_json::from_str(&read(config("mobile.json"))).unwrap_or_default();
    let metered = gtk::Switch::new();
    let prefer = gtk::Switch::new();
    let policy = group();
    page.append(&policy);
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
        add_row(&policy, &line);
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
                    "将断开 4G 上网和 IMS 短信连接，基带仍可驻网。需要管理员验证。"
                } else {
                    "重启后自动恢复。仅在非漫游时连接 4G 和 IMS，流量及短信可能计费。"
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
            if code == Some(0) && active != on {
                s.open("mobile");
                return;
            }
            s.message(match code {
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
        let sms = !on && Path::new("/sys/class/net/cloverims").exists();
        toggle.set_sensitive(!sms && (on || ready));
        toggle.set_label(if on {
            "关闭移动数据"
        } else {
            "开启移动数据"
        });
        state.set_label(if sms {
            "短信专用"
        } else if on {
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
