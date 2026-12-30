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
fn layout(symbols: bool) -> Vec<Vec<(String, i32)>> {
    let mut rows = vec![vec![]; 5];
    let mut group = |y: usize, keys: &str, span: i32| {
        for k in keys.split_whitespace() {
            rows[y].push((k.to_string(), span))
        }
    };
    if symbols {
        group(0, "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12", 2);
        group(0, "退格", 2);
        group(1, "1 2 3 4 5 6 7 8 9 0", 2);
        group(1, "Home End", 4);
        group(2, "- = [ ] ; ' ` , . / \\", 2);
    } else {
        group(0, "Esc", 3);
        group(0, "1 2 3 4 5 6 7 8 9 0", 2);
        group(0, "退格", 3);
        group(1, "Tab", 3);
        group(1, "q w e r t y u i o p -", 2);
        group(1, "=", 3);
        group(2, "Caps", 4);
        group(2, "a s d f g h j k l", 2);
    }
    group(0, "收起", 2);
    group(2, "回车", 6);
    group(3, "Shift", 4);
    group(3, "z x c v b n m , . / ↑ Delete", 2);
    group(4, "中英 符号", 3);
    group(4, "Ctrl Alt", 2);
    group(4, "空格", 9);
    group(4, "Super", 3);
    group(4, "← ↓ →", 2);
    rows
}

pub struct Keyboard {
    win: gtk::ApplicationWindow,
    grid: gtk::Grid,
    corner: gtk::ApplicationWindow,
    ime: gtk::Label,
    ctl: Control,
    indicator: gtk::Button,
    mods: Cell<u32>,
    caps: Cell<bool>,
    symbols: Cell<bool>,
    generation: Cell<u64>,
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
        pad(&grid, 7);
        if let Some(mon) = gtk::gdk::Display::default()
            .unwrap()
            .monitors()
            .item(0)
            .and_downcast::<gtk::gdk::Monitor>()
        {
            win.set_default_size(mon.geometry().width(), 254);
            let weak = win.downgrade();
            mon.connect_geometry_notify(move |m| {
                if let Some(w) = weak.upgrade() {
                    w.set_default_size(m.geometry().width(), 254);
                }
            });
        }
        win.set_child(Some(&grid));
        // This is a separate gesture surface, never an extension of the Dock.
        let corner = layer(app, "clover-keyboard-edge");
        corner.set_layer(Layer::Overlay);
        corner.set_exclusive_zone(-1);
        corner.set_anchor(Edge::Right, true);
        let handle = h(0);
        handle.set_size_request(56, 18);
        handle.add_css_class("reveal-strip");
        let hint = icon("input-keyboard-symbolic", 16);
        hint.set_can_target(false);
        hint.set_hexpand(true);
        hint.set_halign(gtk::Align::Center);
        hint.add_css_class("keyboard-hint");
        handle.append(&hint);
        corner.set_child(Some(&handle));
        let s = Rc::new(Self {
            corner,
            ime: ime.clone(),
            win,
            grid,
            ctl,
            indicator: indicator.clone(),
            mods: Cell::new(0),
            caps: Cell::new(false),
            symbols: Cell::new(false),
            generation: Cell::new(0),
            keys: Default::default(),
        });
        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(&s);
        drag.connect_drag_end(move |_, x, y| {
            if shelf::Position::Bottom.inward(x, y) {
                if let Some(k) = weak.upgrade() {
                    if !k.win.is_visible() {
                        k.toggle()
                    }
                }
            }
        });
        handle.add_controller(drag);
        s.corner.set_visible(true);
        s
    }
    pub fn toggle(self: &Rc<Self>) {
        self.stop();
        if self.win.is_visible() {
            self.win.set_visible(false);
            self.corner.set_visible(true);
            self.ctl.send(Request::Hide);
            self.mods.set(0);
            self.caps.set(false);
            selected(&self.indicator, false);
            let epoch = self.generation.get();
            let weak = Rc::downgrade(self);
            later(30000, move || {
                if let Some(s) = weak.upgrade() {
                    if s.generation.get() == epoch {
                        s.clear()
                    }
                }
            });
            return;
        }
        self.corner.set_visible(false);
        dock::mode(&self.ime);
        selected(&self.indicator, true);
        if self.symbols.replace(false) || self.keys.borrow().is_empty() {
            self.build()
        } else {
            self.labels()
        }
        self.win.present();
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
        for (y, row) in layout(self.symbols.get()).into_iter().enumerate() {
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
                let weak = Rc::downgrade(self);
                let key = k.clone();
                if matches!(k.as_str(), "退格" | "←" | "→" | "↑" | "↓") {
                    let press = gtk::GestureClick::new();
                    press.set_propagation_phase(gtk::PropagationPhase::Capture);
                    press.connect_pressed(move |g, _, _, _| {
                        g.set_state(gtk::EventSequenceState::Claimed);
                        if let Some(s) = weak.upgrade() {
                            s.stop();
                            s.act(&key);
                            let epoch = s.generation.get();
                            let weak = weak.clone();
                            let key = key.clone();
                            later(440, move || {
                                glib::timeout_add_local(Duration::from_millis(65), move || {
                                    if let Some(s) = weak.upgrade() {
                                        if s.generation.get() == epoch && s.win.is_visible() {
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
            if key == "中英" {
                continue;
            }
            selected(
                b,
                self.mods.get() & mask(key) != 0 || (key == "Caps" && self.caps.get()),
            );
            let name = if letter(key) && shift != self.caps.get() {
                key.to_uppercase()
            } else if key == "符号" && self.symbols.get() {
                "ABC".into()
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
        let rows = layout(mode);
        let x = |r: usize, key: &str| {
            rows[r]
                .iter()
                .take_while(|(k, _)| k != key)
                .map(|v| v.1)
                .sum::<i32>()
        };
        assert_eq!(x(3, "↑"), x(4, "↓"));
        assert_eq!(x(4, "←") + 2, x(4, "↓"));
        assert_eq!(x(4, "→") - 2, x(4, "↓"));
        assert_eq!(rows[0].last().unwrap().0, "收起");
        assert_eq!(x(0, "收起"), 26);
        assert_eq!(x(4, "中英"), 0);
        for key in ["收起", "中英"] {
            assert_eq!(rows.iter().flatten().filter(|(k, _)| k == key).count(), 1);
        }
        for row in rows {
            assert_eq!(row.iter().map(|v| v.1).sum::<i32>(), 28);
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
    assert_eq!(code("a"), Some(30));
    assert_eq!(code("F12"), Some(88));
    assert_eq!(code("\\"), Some(43));
}
