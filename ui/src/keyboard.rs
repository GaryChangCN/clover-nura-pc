use super::*;
use wayland::{Control, Request};

fn code(k: &str) -> Option<u32> {
    let special = match k {
        "\\" => 43,
        "Esc" => 1,
        "退格" => 14,
        "Tab" => 15,
        "回车" => 28,
        "空格" => 57,
        "←" => 105,
        "↑" => 103,
        "↓" => 108,
        "→" => 106,
        "Delete" => 111,
        "Home" => 102,
        "End" => 107,
        _ => {
            if let Some(n) = k.strip_prefix('F').and_then(|s| s.parse::<u32>().ok()) {
                return match n {
                    1..=10 => Some(58 + n),
                    11 | 12 => Some(76 + n),
                    _ => None,
                };
            }
            if k.len() != 1 {
                return None;
            }
            return [
                ("1234567890-=", 2),
                ("qwertyuiop[]", 16),
                ("asdfghjkl;'`", 30),
                ("zxcvbnm,./", 44),
            ]
            .into_iter()
            .find_map(|(row, base)| row.find(k).map(|i| base + i as u32));
        }
    };
    Some(special)
}
fn mask(k: &str) -> u32 {
    match k {
        "Shift" => 1,
        "Ctrl" => 4,
        "Alt" => 8,
        "Super" => 64,
        _ => 0,
    }
}
fn layout(symbols: bool, nine: bool) -> Vec<Vec<(String, i32)>> {
    // Eleven equal columns on the main page. Editing functions live on the
    // symbol page to keep letter targets wide, particularly in portrait.
    let rows = if symbols {
        [
            "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 收起",
            "Esc F11 F12 Home End Delete Caps Super Tab ` 退格",
            "- = [ ] ; ' / \\ , . 回车",
            "Shift 1 2 3 4 5 6 7 8 ↑ 9",
            "中英 符号 Ctrl Alt 0 空格 ← ↓ →",
        ]
    } else if nine {
        [
            "清空 ABC DEF 收起",
            "GHI JKL MNO 退格",
            "PQRS TUV WXYZ 回车",
            "中英 符号 空格 , .",
            "",
        ]
    } else {
        [
            "1 2 3 4 5 6 7 8 9 0 收起",
            "q w e r t y u i o p 退格",
            "Tab a s d f g h j k l 回车",
            "Shift z x c v b n m , ↑ .",
            "中英 符号 Ctrl Alt 空格 ← ↓ →",
        ]
    };
    rows.iter()
        .filter(|r| !r.is_empty())
        .enumerate()
        .map(|(y, r)| {
            r.split_whitespace()
                .map(|k| {
                    let span = if nine && !symbols {
                        if y == 3 {
                            if k == "空格" {
                                8
                            } else {
                                4
                            }
                        } else if matches!(k, "收起" | "退格" | "回车") {
                            3
                        } else {
                            7
                        }
                    } else if k == "空格" {
                        if symbols {
                            3
                        } else {
                            4
                        }
                    } else {
                        1
                    };
                    (k.into(), span)
                })
                .collect()
        })
        .collect()
}

fn preference_path() -> std::path::PathBuf {
    config("keyboard-layout")
}
fn preferred() -> bool {
    read(preference_path()) == "t9"
}
pub fn preference(settings: &Rc<settings::Settings>, group: &gtk::Box) {
    let row = settings::setting("input-keyboard-symbolic", "中文布局", "英文始终使用全键盘");
    let select = gtk::DropDown::from_strings(&["全键盘", "九宫格拼音"]);
    select.set_valign(gtk::Align::Center);
    select.set_selected(u32::from(preferred()));
    let weak = Rc::downgrade(settings);
    select.connect_selected_notify(move |select| {
        if (select.selected() == 1) == preferred() {
            return;
        }
        let path = preference_path();
        let mode = if select.selected() == 1 { "t9" } else { "full" };
        if std::fs::create_dir_all(path.parent().unwrap()).is_ok()
            && gio::File::for_path(path)
                .replace_contents(
                    mode.as_bytes(),
                    None,
                    false,
                    gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
                    gio::Cancellable::NONE,
                )
                .is_ok()
        {
            launch_ui(&["keyboard-reload"]);
        } else {
            select.set_selected(u32::from(preferred()));
            if let Some(s) = weak.upgrade() {
                s.message("无法保存键盘布局");
            }
        }
    });
    row.append(&select);
    settings::add_row(group, &row);
}
fn height(w: i32, h: i32) -> i32 {
    if h > w {
        (h * 32 / 100).clamp(318, 448)
    } else {
        (h * 39 / 100).clamp(258, 364)
    }
}
const PAGE: usize = 5;
#[derive(Default)]
struct Composition {
    digits: String,
    page: usize,
    dictionary: Option<t9::Dictionary>,
    loading: bool,
    failed: bool,
}
pub struct Keyboard {
    win: gtk::ApplicationWindow,
    grid: gtk::Grid,
    weak: std::rc::Weak<Self>,
    bar: gtk::Box,
    input: RefCell<Composition>,
    sending: Cell<bool>,
    pending: Cell<u64>,
    nine: Cell<bool>,
    ime: gtk::Label,
    ctl: Control,
    indicator: gtk::Button,
    mods: Cell<u32>,
    caps: Cell<bool>,
    symbols: Cell<bool>,
    generation: Cell<u64>,
    hidden_epoch: Cell<u64>,
    keys: RefCell<Vec<(String, gtk::Button)>>,
}
impl Keyboard {
    pub fn new(
        app: &gtk::Application,
        ctl: Control,
        indicator: &gtk::Button,
        ime: &gtk::Label,
    ) -> Rc<Self> {
        let win = layer(app, "clover-keyboard");
        win.set_resizable(true);
        win.set_anchor(Edge::Left, true);
        win.set_anchor(Edge::Right, true);
        win.add_css_class("keyboard");
        let grid = gtk::Grid::builder()
            .column_homogeneous(true)
            .row_homogeneous(true)
            .row_spacing(5)
            .column_spacing(4)
            .build();
        grid.set_hexpand(true);
        let frame = v(5);
        let bar = h(5);
        bar.set_height_request(56);
        bar.set_visible(false);
        frame.append(&bar);
        frame.append(&grid);
        grid.set_vexpand(true);
        pad(&frame, 7);
        if let Some(mon) = gtk::gdk::Display::default()
            .unwrap()
            .monitors()
            .item(0)
            .and_downcast::<gtk::gdk::Monitor>()
        {
            win.set_default_size(
                mon.geometry().width(),
                height(mon.geometry().width(), mon.geometry().height()),
            );
            let weak = win.downgrade();
            mon.connect_geometry_notify(move |m| {
                if let Some(w) = weak.upgrade() {
                    w.set_default_size(
                        m.geometry().width(),
                        height(m.geometry().width(), m.geometry().height()),
                    );
                }
            });
        }
        win.set_child(Some(&frame));
        let s = Rc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            bar,
            input: Default::default(),
            sending: Cell::new(false),
            pending: Cell::new(0),
            nine: Cell::new(preferred()),
            ime: ime.clone(),
            win,
            grid,
            ctl,
            indicator: indicator.clone(),
            mods: Cell::new(0),
            caps: Cell::new(false),
            symbols: Cell::new(false),
            generation: Cell::new(0),
            hidden_epoch: Cell::new(0),
            keys: Default::default(),
        });
        let weak = Rc::downgrade(&s);
        ime.connect_label_notify(move |_| {
            if let Some(s) = weak
                .upgrade()
                .filter(|s| s.win.is_visible() && !s.sending.get() && s.nine.get())
            {
                if s.nine() != s.bar.is_visible() {
                    s.cancel();
                    s.mods.set(0);
                    s.build();
                }
            }
        });
        s
    }
    pub fn reload(self: &Rc<Self>) {
        self.nine.set(preferred());
        self.symbols.set(false);
        self.mods.set(0);
        self.caps.set(false);
        self.cancel();
        self.clear();
        if self.win.is_visible() {
            self.build()
        }
    }
    fn nine(&self) -> bool {
        self.nine.get() && self.ime.text() == "中" && !self.symbols.get()
    }
    pub fn cancel(&self) {
        self.stop();
        self.pending.set(self.pending.get().wrapping_add(1));
        let mut input = self.input.borrow_mut();
        input.digits.clear();
        input.page = 0;
        drop(input);
        self.candidates();
    }
    fn load(self: &Rc<Self>) {
        let mut input = self.input.borrow_mut();
        if input.loading || input.dictionary.is_some() {
            return;
        }
        input.loading = true;
        input.failed = false;
        let dir = glib::user_data_dir().join("fcitx5/rime/cn_dicts");
        let weak = Rc::downgrade(self);
        spawn(async move {
            let dict = gio::spawn_blocking(move || t9::Dictionary::load(&dir))
                .await
                .ok()
                .flatten();
            if let Some(s) = weak.upgrade() {
                let mut t = s.input.borrow_mut();
                t.loading = false;
                t.failed = dict.is_none();
                t.dictionary = dict;
                drop(t);
                s.candidates()
            }
        })
    }
    fn candidates(&self) {
        clear(&self.bar);
        if !self.nine() || !self.win.is_visible() {
            return;
        }
        let input = self.input.borrow();
        let digits = &input.digits;
        if input.failed || digits.is_empty() {
            let hint = if input.failed {
                "雾凇词库不可用，请切换全键盘"
            } else if input.loading {
                "正在读取雾凇词库…"
            } else {
                "九宫格拼音  ·  按 64426 输入「你好」"
            };
            let l = label(hint);
            l.set_hexpand(true);
            self.bar.append(&l);
            return;
        }
        let Some(dict) = input.dictionary.as_ref() else {
            self.bar.append(&label(digits));
            return;
        };
        let words = dict.words(digits);
        let l = label(digits);
        l.set_max_width_chars(9);
        l.set_ellipsize(gtk::pango::EllipsizeMode::Start);
        l.add_css_class("ime");
        self.bar.append(&l);
        if words.is_empty() {
            self.bar.append(&label("继续输入或退格"));
            return;
        }
        let choices = h(4);
        choices.set_homogeneous(true);
        choices.set_hexpand(true);
        let start = input.page * PAGE;
        for (i, word) in words.iter().skip(start).take(PAGE).enumerate() {
            let b = gtk::Button::new();
            b.set_focusable(false);
            let stack = v(0);
            let name = label(word.text);
            let spelling = label(word.pinyin);
            for item in [&name, &spelling] {
                item.set_xalign(0.5);
                item.set_ellipsize(gtk::pango::EllipsizeMode::End);
                stack.append(item)
            }
            spelling.add_css_class("spelling");
            b.set_child(Some(&stack));
            b.set_tooltip_text(Some(&format!("{} · {}", word.text, word.pinyin)));
            let weak = self.weak.clone();
            b.connect_clicked(move |_| {
                if let Some(s) = weak.upgrade() {
                    s.commit(start + i)
                }
            });
            choices.append(&b);
        }
        self.bar.append(&choices);
        for (k, on) in [("‹", start > 0), ("›", start + PAGE < words.len())] {
            let weak = self.weak.clone();
            let b = button(k, move || {
                if let Some(s) = weak.upgrade() {
                    let mut t = s.input.borrow_mut();
                    t.page = if k == "‹" {
                        t.page.saturating_sub(1)
                    } else {
                        t.page + 1
                    };
                    drop(t);
                    s.candidates();
                }
            });
            b.set_focusable(false);
            b.set_width_request(46);
            b.set_sensitive(on);
            self.bar.append(&b);
        }
    }
    fn commit(self: &Rc<Self>, index: usize) {
        if self.sending.get() {
            return;
        }
        let input = self.input.borrow();
        let Some(dict) = input.dictionary.as_ref() else {
            return;
        };
        let words = dict.words(&input.digits);
        let Some(word) = words.get(index) else { return };
        let (text, used) = (word.text.to_string(), word.used);
        let weak = Rc::downgrade(self);
        let epoch = self.pending.get();
        self.sending.set(true);
        self.win.set_sensitive(false);
        spawn(async move {
            let ready = dock::ime("Deactivate").await.is_some();
            let mut sent = false;
            if let Some(s) = weak
                .upgrade()
                .filter(|s| ready && s.pending.get() == epoch && s.win.is_visible())
            {
                let (tx, rx) = async_channel::bounded(1);
                s.ctl.send(Request::Text(text, tx));
                sent = rx.recv().await.unwrap_or(false);
            }
            if ready {
                dock::ime("Activate").await;
            }
            if let Some(s) = weak.upgrade() {
                s.sending.set(false);
                s.win.set_sensitive(true);
                if epoch == s.pending.get() {
                    if sent {
                        let mut t = s.input.borrow_mut();
                        t.digits.drain(..used);
                        t.page = 0;
                    } else {
                        launch(&["notify-send", "九宫格", "未能插入，请重新选择候选词"]);
                    }
                }
                dock::mode(&s.ime);
                s.candidates();
            }
        });
    }
    pub fn toggle(self: &Rc<Self>) {
        self.stop();
        if self.win.is_visible() {
            self.win.set_visible(false);
            self.cancel();
            self.ctl.send(Request::Hide);
            self.mods.set(0);
            if self.symbols.replace(false) {
                self.clear();
            }
            self.caps.set(false);
            selected(&self.indicator, false);
            let epoch = self.hidden_epoch.get().wrapping_add(1);
            self.hidden_epoch.set(epoch);
            let weak = Rc::downgrade(self);
            later(30000, move || {
                if let Some(s) = weak.upgrade() {
                    if !s.win.is_visible() && s.hidden_epoch.get() == epoch {
                        s.input.borrow_mut().dictionary = None;
                        s.clear()
                    }
                }
            });
            return;
        }
        dock::mode(&self.ime);
        selected(&self.indicator, true);
        self.symbols.set(false);
        if self.keys.borrow().is_empty() || self.nine.get() || self.bar.is_visible() {
            self.build()
        } else {
            self.labels()
        }
        self.win.present();
        self.candidates();
    }
    fn stop(&self) {
        self.generation.set(self.generation.get() + 1)
    }
    fn clear(&self) {
        self.keys.borrow_mut().clear();
        while let Some(c) = self.grid.first_child() {
            self.grid.remove(&c)
        }
    }
    fn build(self: &Rc<Self>) {
        self.clear();
        self.stop();
        let nine = self.nine();
        self.bar.set_visible(nine);
        if nine {
            self.load();
        }
        self.candidates();
        for (y, row) in layout(self.symbols.get(), nine).into_iter().enumerate() {
            let mut x = 0;
            for (k, span) in row {
                let b = gtk::Button::with_label(&k);
                b.set_focusable(false);
                b.set_can_focus(false);
                if let Some(i) = t9::KEYS.iter().position(|&name| name == k) {
                    b.set_label(&format!("{}   {k}", i + 2));
                    b.add_css_class("nine");
                } else if k.chars().count() > 1 {
                    b.add_css_class("fn")
                }
                if k == "中英" {
                    b.set_tooltip_text(Some("切换中英输入法"));
                    let name = gtk::Label::new(None);
                    self.ime
                        .bind_property("label", &name, "label")
                        .sync_create()
                        .build();
                    name.add_css_class("ime");
                    b.set_child(Some(&name));
                }
                if k == "回车" {
                    b.add_css_class("enter")
                }
                let weak = Rc::downgrade(self);
                let key = k.clone();
                if matches!(k.as_str(), "退格" | "←" | "→" | "↑" | "↓") {
                    let press = gtk::GestureClick::new();
                    press.set_propagation_phase(gtk::PropagationPhase::Capture);
                    press.connect_pressed(move |g, _, _, _| {
                        g.set_state(gtk::EventSequenceState::Claimed);
                        if let Some(s) = weak.upgrade() {
                            s.stop();
                            let composing = key == "退格" && !s.input.borrow().digits.is_empty();
                            s.act(&key);
                            let epoch = s.generation.get();
                            let weak = weak.clone();
                            let key = key.clone();
                            later(440, move || {
                                glib::timeout_add_local(Duration::from_millis(65), move || {
                                    if let Some(s) = weak.upgrade() {
                                        if s.generation.get() == epoch
                                            && s.win.is_visible()
                                            && !(composing && s.input.borrow().digits.is_empty())
                                        {
                                            s.act(&key);
                                            return glib::ControlFlow::Continue;
                                        }
                                    }
                                    glib::ControlFlow::Break
                                });
                            });
                        }
                    });
                    let weak = Rc::downgrade(self);
                    press.connect_released(move |_, _, _, _| {
                        if let Some(s) = weak.upgrade() {
                            s.stop()
                        }
                    });
                    let weak = Rc::downgrade(self);
                    press.connect_cancel(move |_, _| {
                        if let Some(s) = weak.upgrade() {
                            s.stop()
                        }
                    });
                    let motion = gtk::EventControllerMotion::new();
                    let weak = Rc::downgrade(self);
                    motion.connect_leave(move |_| {
                        if let Some(s) = weak.upgrade() {
                            s.stop()
                        }
                    });
                    b.add_controller(motion);
                    b.add_controller(press);
                } else {
                    b.connect_clicked(move |_| {
                        if let Some(s) = weak.upgrade() {
                            s.stop();
                            s.act(&key)
                        }
                    });
                }
                self.grid.attach(&b, x, y as i32, span, 1);
                x += span;
                self.keys.borrow_mut().push((k, b));
            }
        }
        self.labels()
    }
    fn act(self: &Rc<Self>, k: &str) {
        if self.sending.get() {
            return;
        }
        if self.nine() {
            let mut input = self.input.borrow_mut();
            if let Some(i) = t9::KEYS.iter().position(|&name| name == k) {
                if input.digits.len() < t9::MAX {
                    input.digits.push((b'2' + i as u8) as char);
                }
            } else if k == "清空" {
                input.digits.clear()
            } else if k == "退格" && !input.digits.is_empty() {
                input.digits.pop();
            } else if matches!(k, "空格" | "回车") && !input.digits.is_empty() {
                let index = input.page * PAGE;
                drop(input);
                return self.commit(index);
            } else {
                drop(input);
                if matches!(k, "中英" | "符号") {
                    self.cancel()
                }
                return self.normal(k);
            }
            input.page = 0;
            drop(input);
            return self.candidates();
        }
        self.normal(k)
    }
    fn normal(self: &Rc<Self>, k: &str) {
        match k {
            "收起" => return self.toggle(),
            "中英" => {
                self.mods.set(0);
                dock::toggle_ime(&self.ime);
            }
            "符号" => {
                self.symbols.set(!self.symbols.get());
                return self.build();
            }
            "Caps" => self.caps.set(!self.caps.get()),
            _ if mask(k) != 0 => self.mods.set(self.mods.get() ^ mask(k)),
            _ => {
                if let Some(c) = code(k) {
                    let m = self.mods.replace(0);
                    self.ctl
                        .send(Request::Tap(c, m ^ u32::from(self.caps.get() && letter(k))));
                    if m == 0 {
                        return;
                    }
                }
            }
        }
        self.labels()
    }
    fn labels(&self) {
        let shift = self.mods.get() & 1 != 0;
        for (key, b) in self.keys.borrow().iter() {
            if key == "中英" || t9::KEYS.contains(&key.as_str()) {
                continue;
            }
            selected(
                b,
                self.mods.get() & mask(key) != 0 || (key == "Caps" && self.caps.get()),
            );
            let name = if letter(key) && shift != self.caps.get() {
                key.to_uppercase()
            } else if key == "符号" && self.symbols.get() {
                if self.nine.get() && self.ime.text() == "中" {
                    "九宫格".into()
                } else {
                    "ABC".into()
                }
            } else if shift && key.len() == 1 {
                "1234567890-=[];'`,./\\"
                    .find(key)
                    .map(|i| ("!@#$%^&*()_+{}:\"~<>?|".as_bytes()[i] as char).to_string())
                    .unwrap_or_else(|| key.clone())
            } else {
                key.clone()
            };
            if b.label().as_deref() != Some(&name) {
                b.set_label(&name)
            }
        }
    }
}
fn letter(k: &str) -> bool {
    k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic()
}
#[test]
fn key_matrix() {
    for mode in [true, false] {
        let rows = layout(mode, false);
        let x = |r: usize, key: &str| {
            rows[r]
                .iter()
                .take_while(|(k, _)| k != key)
                .map(|v| v.1)
                .sum::<i32>()
        };
        assert_eq!(x(3, "↑"), x(4, "↓"));
        assert_eq!(x(4, "←") + 1, x(4, "↓"));
        assert_eq!(x(4, "→") - 1, x(4, "↓"));
        assert_eq!(rows[0].last().unwrap().0, "收起");
        assert_eq!(x(0, "收起"), 10);
        assert_eq!(x(4, "中英"), 0);
        for key in ["收起", "中英"] {
            assert_eq!(rows.iter().flatten().filter(|(k, _)| k == key).count(), 1);
        }
        for row in rows {
            assert_eq!(row.iter().map(|v| v.1).sum::<i32>(), 11);
            for (k, _) in row {
                assert!(
                    code(&k).is_some()
                        || mask(&k) > 0
                        || matches!(k.as_str(), "Caps" | "符号" | "收起" | "中英"),
                    "{k}"
                )
            }
        }
    }
    let nine = layout(false, true);
    assert!(nine
        .iter()
        .all(|r| r.iter().map(|k| k.1).sum::<i32>() == 24));
    assert_eq!(nine[0].last().unwrap().0, "收起");
    assert_eq!(nine[3][0].0, "中英");
    assert!(height(800, 1280) > height(1280, 800));
    assert_eq!(code("a"), Some(30));
    assert_eq!(code("F12"), Some(88));
    assert_eq!(code("\\"), Some(43));
}
