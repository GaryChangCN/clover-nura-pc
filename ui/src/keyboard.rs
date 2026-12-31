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
            "分词 ABC DEF 退格",
            "GHI JKL MNO",
            "PQRS TUV WXYZ 回车",
            "中英 符号 , 空格 .",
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
                                6
                            } else {
                                1
                            }
                        } else if matches!(k, "退格" | "回车") {
                            2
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
// Keep the candidate strip and keys on one centered layer in landscape.
fn panel_size(w: i32, h: i32, nine: bool) -> (i32, i32) {
    if nine && w > h {
        (
            w.min((h * 96 / 100).clamp(640, 840)),
            (h * 42 / 100).clamp(258, 364),
        )
    } else {
        (w, height(w, h))
    }
}
fn page_size(width: i32) -> usize {
    ((width - 220) / 102).clamp(3, 9) as usize
}

fn divider() -> gtk::Separator {
    let s = gtk::Separator::new(Vertical);
    s.set_margin_top(12);
    s.set_margin_bottom(12);
    s
}
fn nine_key(b: &gtk::Button, key: &str) {
    if let Some(digit) = t9::KEYS
        .iter()
        .position(|&k| k == key)
        .map(|i| i + 2)
        .or_else(|| (key == "分词").then_some(1))
    {
        let face = gtk::Overlay::new();
        let letters = gtk::Label::new(Some(key));
        let index = label(&digit.to_string());
        index.add_css_class("key-index");
        index.set_halign(gtk::Align::Start);
        index.set_valign(gtk::Align::Start);
        face.set_child(Some(&letters));
        face.add_overlay(&index);
        b.set_child(Some(&face));
        b.add_css_class("nine");
        if digit == 1 {
            b.add_css_class("segment");
        }
        b.set_tooltip_text(Some(&format!("{digit} {key}")));
    } else if matches!(key, "收起" | "退格" | "回车") {
        let glyph = gtk::DrawingArea::new();
        glyph.set_content_width(24);
        glyph.set_content_height(24);
        glyph.set_valign(gtk::Align::Center);
        glyph.set_halign(gtk::Align::Center);
        let paths: &'static [&[(f64, f64)]] = match key {
            "收起" => &[&[(5., 9.), (12., 16.), (19., 9.)]],
            "退格" => &[
                &[
                    (2., 12.),
                    (8., 4.5),
                    (22., 4.5),
                    (22., 19.5),
                    (8., 19.5),
                    (2., 12.),
                ],
                &[(11., 9.), (17., 15.)],
                &[(17., 9.), (11., 15.)],
            ],
            _ => &[
                &[(21., 5.), (21., 14.), (4., 14.)],
                &[(9., 9.), (4., 14.), (9., 19.)],
            ],
        };
        glyph.set_draw_func(move |w, ctx, _, _| {
            let color = w.color();
            ctx.set_source_rgba(
                color.red() as f64,
                color.green() as f64,
                color.blue() as f64,
                color.alpha() as f64,
            );
            ctx.set_line_width(1.8);
            ctx.set_line_cap(gtk::cairo::LineCap::Round);
            ctx.set_line_join(gtk::cairo::LineJoin::Round);
            for p in paths {
                ctx.move_to(p[0].0, p[0].1);
                for &(x, y) in &p[1..] {
                    ctx.line_to(x, y);
                }
                let _ = ctx.stroke();
            }
        });
        b.set_child(Some(&glyph));
        b.set_tooltip_text(Some(key));
    }
}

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
    suggestions: gtk::Box,
    footer: gtk::Grid,
    monitor: Option<gtk::gdk::Monitor>,
    page_size: Cell<usize>,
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
        let bar = h(2);
        bar.add_css_class("suggestions");
        bar.set_height_request(44);
        // Only the left part is rebuilt on input. Keep the hide target stationary.
        let suggestions = h(2);
        suggestions.set_hexpand(true);
        bar.append(&suggestions);
        bar.append(&divider());
        let hide = gtk::Button::new();
        hide.set_focusable(false);
        hide.add_css_class("bar-action");
        nine_key(&hide, "收起");
        hide.update_property(&[gtk::accessible::Property::Label("收起键盘")]);
        bar.append(&hide);
        let footer = gtk::Grid::builder()
            .column_homogeneous(true)
            .column_spacing(5)
            .build();
        footer.add_css_class("t9-footer");
        footer.set_visible(false);
        bar.set_visible(false);
        frame.append(&bar);
        frame.append(&grid);
        frame.append(&footer);
        grid.set_vexpand(true);
        pad(&frame, 7);
        let monitor = gtk::gdk::Display::default()
            .unwrap()
            .monitors()
            .item(0)
            .and_downcast::<gtk::gdk::Monitor>();
        win.set_child(Some(&frame));
        let s = Rc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            bar,
            suggestions,
            footer,
            monitor: monitor.clone(),
            page_size: Cell::new(5),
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
        hide.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.toggle();
            }
        });
        if let Some(mon) = monitor {
            let weak = Rc::downgrade(&s);
            mon.connect_geometry_notify(move |_| {
                if let Some(s) = weak.upgrade() {
                    s.resize(s.bar.is_visible());
                    s.input.borrow_mut().page = 0;
                    s.candidates();
                }
            });
        }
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
    fn resize(&self, nine: bool) {
        let Some(mon) = &self.monitor else { return };
        let screen = mon.geometry();
        let (w, h) = panel_size(screen.width(), screen.height(), nine);
        let spare = screen.width() - w;
        self.win.set_margin(Edge::Left, spare / 2);
        self.win.set_margin(Edge::Right, spare - spare / 2);
        if spare > 0 {
            self.win.add_css_class("compact")
        } else {
            self.win.remove_css_class("compact")
        }
        self.win.set_default_size(w, h);
        self.page_size.set(page_size(w));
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
        clear(&self.suggestions);
        // Rime is temporarily deactivated for Unicode insertion. Follow the
        // mounted layout while the input method status catches up.
        if !self.bar.is_visible() || !self.win.is_visible() {
            return;
        }
        let input = self.input.borrow();
        let digits = &input.digits;
        if input.failed || input.loading {
            let hint = if input.failed {
                "雾凇词库不可用，请切换全键盘"
            } else {
                "正在读取雾凇词库…"
            };
            self.suggestions.append(&label(hint));
            return;
        }
        if digits.is_empty() {
            let strip = h(0);
            strip.set_homogeneous(true);
            strip.set_hexpand(true);
            for mark in ["，", "。", "？", "！", "、", "：", "；", "…", "（", "）"] {
                let weak = self.weak.clone();
                let key = button(mark, move || {
                    if let Some(s) = weak.upgrade() {
                        s.insert(mark.to_string(), 0);
                    }
                });
                key.set_focusable(false);
                key.add_css_class("punct");
                strip.append(&key);
            }
            self.suggestions.append(&strip);
            return;
        }
        let Some(dict) = input.dictionary.as_ref() else {
            return;
        };
        let words = dict.words(digits);
        let page = self.page_size.get();
        let start = input.page * page;
        let spelling = match words.get(start) {
            Some(word) if word.used == digits.len() => format!(
                "{}{}",
                word.pinyin,
                if digits.ends_with('\'') { " ·" } else { "" }
            ),
            Some(word) => format!("{} {}", word.pinyin, &digits[word.used..]),
            None => digits.clone(),
        };
        let preedit = label(&spelling);
        preedit.set_ellipsize(gtk::pango::EllipsizeMode::Start);
        preedit.set_max_width_chars(11);
        preedit.set_width_chars(6);
        preedit.set_margin_start(8);
        preedit.set_tooltip_text(Some(digits));
        preedit.add_css_class("spelling");
        self.suggestions.append(&preedit);
        let weak = self.weak.clone();
        let clear = button("×", move || {
            if let Some(s) = weak.upgrade() {
                s.cancel()
            }
        });
        clear.set_tooltip_text(Some("清空拼音"));
        clear.set_focusable(false);
        clear.add_css_class("bar-action");
        self.suggestions.append(&clear);
        self.suggestions.append(&divider());
        if words.is_empty() {
            self.suggestions.append(&label("继续输入或退格"));
            return;
        }
        let choices = h(0);
        choices.set_homogeneous(true);
        choices.set_hexpand(true);
        for (i, word) in words.iter().skip(start).take(page).enumerate() {
            let weak = self.weak.clone();
            let b = button("", move || {
                if let Some(s) = weak.upgrade() {
                    s.commit(start + i)
                }
            });
            b.set_focusable(false);
            let name = label(word.text);
            name.set_xalign(0.5);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            b.set_child(Some(&name));
            b.set_tooltip_text(Some(&format!("{} · {}", word.text, word.pinyin)));
            if i == 0 {
                b.add_css_class("first-choice");
            }
            choices.append(&b);
        }
        for _ in words.len().saturating_sub(start)..page {
            choices.append(&label(""));
        }
        self.suggestions.append(&choices);
        self.suggestions.append(&divider());
        for (prev, on) in [(true, start > 0), (false, start + page < words.len())] {
            let weak = self.weak.clone();
            let b = button("", move || {
                if let Some(s) = weak.upgrade() {
                    let mut t = s.input.borrow_mut();
                    t.page = if prev {
                        t.page.saturating_sub(1)
                    } else {
                        t.page + 1
                    };
                    drop(t);
                    s.candidates();
                }
            });
            b.set_child(Some(&icon(
                if prev {
                    "go-previous-symbolic"
                } else {
                    "go-next-symbolic"
                },
                18,
            )));
            b.set_tooltip_text(Some(if prev { "上一页" } else { "下一页" }));
            b.set_focusable(false);
            b.add_css_class("bar-action");
            b.set_sensitive(on);
            self.suggestions.append(&b);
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
        drop(input);
        self.insert(text, used)
    }
    fn insert(self: &Rc<Self>, text: String, used: usize) {
        if self.sending.get() {
            return;
        }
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
        for grid in [&self.grid, &self.footer] {
            while let Some(c) = grid.first_child() {
                grid.remove(&c)
            }
        }
    }
    fn build(self: &Rc<Self>) {
        self.clear();
        self.stop();
        let nine = self.nine();
        self.resize(nine);
        self.bar.set_visible(nine);
        self.footer.set_visible(nine);
        self.grid.set_row_spacing(if nine { 6 } else { 5 });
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
                if k.chars().count() > 1 {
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
                if nine {
                    nine_key(&b, &k);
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
                if nine && y == 3 {
                    self.footer.attach(&b, x, 0, span, 1)
                } else if nine {
                    // Six tracks fit three letter rows alongside two editing keys.
                    let (row, rows) = match k.as_str() {
                        "退格" => (0, 3),
                        "回车" => (3, 3),
                        _ => (2 * y as i32, 2),
                    };
                    self.grid.attach(&b, x, row, span, rows);
                } else {
                    self.grid.attach(&b, x, y as i32, span, 1);
                }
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
        if self.bar.is_visible() {
            let mut input = self.input.borrow_mut();
            if let Some(i) = t9::KEYS.iter().position(|&name| name == k) {
                if input.digits.bytes().filter(u8::is_ascii_digit).count() < t9::MAX {
                    input.digits.push((b'2' + i as u8) as char);
                }
            } else if k == "分词" {
                if !input.digits.is_empty() && !input.digits.ends_with('\'') {
                    input.digits.push('\'');
                }
            } else if k == "退格" && !input.digits.is_empty() {
                input.digits.pop();
            } else if matches!(k, "空格" | "回车") && !input.digits.is_empty() {
                let index = input.page * self.page_size.get();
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
            if key == "中英" || self.nine() {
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
    for row in &nine[..3] {
        assert!(row[..3].iter().all(|k| k.1 == 7));
    }
    assert_eq!(nine[0][3], ("退格".into(), 2));
    assert_eq!(nine[1].len(), 3);
    assert_eq!(nine[2][3], ("回车".into(), 2));
    assert!(nine.iter().flatten().all(|(k, _)| k != "收起"));
    assert_eq!(nine[3].iter().map(|k| k.1).sum::<i32>(), 10);
    assert_eq!(page_size(800), 5);
    assert_eq!(panel_size(800, 1280, true), (800, 409));
    assert_eq!(panel_size(1280, 800, true), (768, 336));
    assert_eq!(panel_size(1280, 800, false), (1280, 312));
    assert_eq!(page_size(768), 5);
    assert_eq!(nine[3][0].0, "中英");
    assert!(height(800, 1280) > height(1280, 800));
    assert_eq!(code("a"), Some(30));
    assert_eq!(code("F12"), Some(88));
    assert_eq!(code("\\"), Some(43));
}
