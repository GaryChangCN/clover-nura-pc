//! Only the centered grip receives input while hidden. Manual dismissal is
//! transient. Only the auto-hide preference enables timers and overlay mode.
use super::*;
use serde_json::{json, Value};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Compact,
    #[default]
    Standard,
    Large,
}
impl Size {
    pub fn icon(self) -> i32 {
        match self {
            Self::Compact => 26,
            Self::Standard => 30,
            Self::Large => 38,
        }
    }
    pub fn class(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Large => "large",
        }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Position {
    #[default]
    Bottom,
    Left,
    Right,
}
impl Position {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
    pub fn side(self) -> bool {
        self != Self::Bottom
    }
    pub fn parse(value: &str) -> Self {
        match value {
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::Bottom,
        }
    }
    fn anchor(self, w: &gtk::ApplicationWindow) {
        w.set_anchor(Edge::Bottom, self == Self::Bottom);
        w.set_anchor(Edge::Left, self == Self::Left);
        w.set_anchor(Edge::Right, self == Self::Right);
    }
    pub fn inward(self, dx: f64, dy: f64) -> bool {
        let (inward, across) = match self {
            Self::Bottom => (-dy, dx),
            Self::Left => (dx, dy),
            Self::Right => (-dx, dy),
        };
        inward >= 18. && inward > across.abs() * 0.7
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Preferences {
    pub position: Position,
    pub size: Size,
    pub hide: bool,
}
impl Preferences {
    fn parse(raw: &str) -> Self {
        let data: Value = serde_json::from_str(raw).unwrap_or_default();
        Self {
            position: Position::parse(data["position"].as_str().unwrap_or("")),
            size: match data["size"].as_str() {
                Some("large") => Size::Large,
                Some("compact") => Size::Compact,
                _ => Size::Standard,
            },
            hide: data["auto_hide"].as_bool().unwrap_or(false),
        }
    }
    pub fn load() -> Self {
        Self::parse(&read(config("dock.json")))
    }
    pub fn save(self) -> std::io::Result<()> {
        let path = config("dock.json");
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("new-{}", std::process::id()));
        std::fs::write(
            &tmp,
            json!({"position":self.position.name(),"size":self.size.class(),"auto_hide":self.hide})
                .to_string(),
        )?;
        std::fs::rename(tmp, path)
    }
}
fn popup_visible(widget: &gtk::Widget) -> bool {
    if widget.is::<gtk::Popover>() && widget.is_mapped() {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if popup_visible(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}
fn is_touch(ctrl: &impl IsA<gtk::EventController>) -> bool {
    ctrl.current_event_device()
        .is_some_and(|dev| dev.source() == gtk::gdk::InputSource::Touchscreen)
}
pub struct Shelf {
    win: gtk::ApplicationWindow,
    edge: gtk::ApplicationWindow,
    bar: gtk::Box,
    strip: gtk::Box,
    grip: gtk::Box,
    hide_button: gtk::Button,
    current: Cell<Option<Preferences>>,
    pointer: Cell<bool>,
    held: Cell<bool>,
    touching: Cell<bool>,
    timer: RefCell<Option<glib::SourceId>>,
    hover: Cell<u64>,
    monitor: RefCell<Option<gio::FileMonitor>>,
}
impl Shelf {
    pub fn new(
        app: &gtk::Application,
        win: &gtk::ApplicationWindow,
        bar: &gtk::Box,
        tray: &gtk::Box,
    ) -> Rc<Self> {
        let edge = layer(app, "clover-dock-edge");
        edge.set_layer(Layer::Overlay);
        edge.set_exclusive_zone(0);
        let strip = h(0);
        strip.add_css_class("reveal-strip");
        let grip = h(0);
        grip.add_css_class("reveal-grip");

        grip.set_valign(gtk::Align::Center);
        grip.set_halign(gtk::Align::Center);
        grip.set_hexpand(true);
        grip.set_vexpand(true);
        grip.set_can_target(false);
        strip.append(&grip);
        edge.set_child(Some(&strip));
        let hide_button = gtk::Button::new();
        hide_button.set_tooltip_text(Some("隐藏 Dock"));
        hide_button.add_css_class("collapse");
        tray.append(&hide_button);
        let s = Rc::new(Self {
            strip: strip.clone(),
            grip,
            hide_button,
            win: win.clone(),
            bar: bar.clone(),
            edge,
            current: Cell::new(None),
            pointer: Cell::new(false),
            held: Cell::new(false),
            touching: Cell::new(false),
            timer: Default::default(),
            hover: Cell::new(0),
            monitor: Default::default(),
        });
        let weak = Rc::downgrade(&s);
        s.hide_button.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.dismiss()
            }
        });
        let drag = gtk::GestureDrag::new();
        let weak = Rc::downgrade(&s);
        drag.connect_drag_update(move |_, x, y| {
            if let Some(s) = weak.upgrade() {
                if s.edge.is_visible() && s.position().inward(x, y) {
                    s.show()
                }
            }
        });
        strip.add_controller(drag);
        // A mouse can click the grip even when hover-to-reveal is disabled.
        let click = gtk::GestureClick::new();
        let weak = Rc::downgrade(&s);
        click.connect_released(move |g, _, x, y| {
            if is_touch(g) {
                return;
            }
            if let Some(s) = weak.upgrade() {
                if s.edge.is_visible() && s.strip.contains(x, y) {
                    s.show()
                }
            }
        });
        strip.add_controller(click);
        let mouse = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&s);
        mouse.connect_enter(move |ctrl, _, _| {
            if is_touch(ctrl) {
                return;
            }
            if let Some(s) = weak.upgrade() {
                let id = s.hover.get() + 1;
                s.hover.set(id);
                let weak = weak.clone();
                later(170, move || {
                    if let Some(s) = weak.upgrade() {
                        if id == s.hover.get()
                            && s.edge.is_visible()
                            && s.current.get().is_some_and(|p| p.hide)
                        {
                            s.show()
                        }
                    }
                })
            }
        });
        let weak = Rc::downgrade(&s);
        mouse.connect_leave(move |_| {
            if let Some(s) = weak.upgrade() {
                s.hover.set(s.hover.get() + 1)
            }
        });
        strip.add_controller(mouse);
        let inside = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&s);
        inside.connect_enter(move |m, _, _| {
            if !is_touch(m) {
                if let Some(s) = weak.upgrade() {
                    s.pointer.set(true);
                    s.cancel()
                }
            }
        });
        let weak = Rc::downgrade(&s);
        inside.connect_leave(move |_| {
            if let Some(s) = weak.upgrade() {
                s.pointer.set(false);
                s.arm(750)
            }
        });
        win.add_controller(inside);
        let events = gtk::EventControllerLegacy::new();
        events.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&s);
        events.connect_event(move |_, event| {
            use gtk::gdk::EventType::*;
            if let Some(s) = weak.upgrade() {
                match event.event_type() {
                    TouchBegin | ButtonPress => {
                        s.touching.set(true);
                        s.cancel()
                    }
                    TouchEnd | TouchCancel | ButtonRelease => {
                        s.touching.set(false);
                        if matches!(event.event_type(), TouchEnd | TouchCancel) {
                            s.pointer.set(false)
                        }
                        s.arm(2600)
                    }
                    _ => (),
                }
            }
            glib::Propagation::Proceed
        });
        win.add_controller(events);
        s
    }
    pub fn watch(&self, changed: impl Fn() + 'static) {
        let dir = glib::user_config_dir().join("clover");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(m) = gio::File::for_path(dir)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        {
            m.connect_changed(move |_, file, other, _| {
                if [Some(file), other]
                    .into_iter()
                    .flatten()
                    .any(|f| f.path().as_ref() == Some(&config("dock.json")))
                {
                    changed()
                }
            });
            self.monitor.replace(Some(m));
        }
    }
    pub fn size(&self) -> Size {
        self.current.get().unwrap_or_default().size
    }
    // A pinned shelf already reserves its space via the exclusive zone.
    pub fn overlays_left(&self) -> bool {
        self.current
            .get()
            .is_some_and(|p| p.position == Position::Left && p.hide)
    }
    pub fn position(&self) -> Position {
        self.current.get().unwrap_or_default().position
    }
    pub fn keep_visible(self: &Rc<Self>, held: bool) {
        self.held.set(held);
        self.hide_button.set_sensitive(!held);
        if held {
            self.show()
        } else {
            self.arm(1800)
        }
    }
    fn dismiss(&self) {
        if self.held.get() {
            return;
        }
        self.cancel();
        self.pointer.set(false);
        self.touching.set(false);
        self.win.set_visible(false);
        self.edge.set_visible(true);
    }
    pub fn configure(self: &Rc<Self>) -> bool {
        let p = Preferences::load();
        if self.current.replace(Some(p)) == Some(p) {
            return false;
        }
        self.cancel();
        self.pointer.set(false);
        self.touching.set(false);
        for size in [Size::Compact, Size::Standard, Size::Large] {
            self.bar.remove_css_class(size.class())
        }
        self.bar.add_css_class(p.size.class());
        let pos = p.position;
        let side = pos.side();
        self.win.set_visible(false);
        self.edge.set_visible(false);
        pos.anchor(&self.win);
        // Only the visible taskbar spans the display. The hidden grip stays small.
        self.win.set_resizable(true);
        self.win.set_anchor(Edge::Top, side);
        self.win.set_anchor(Edge::Bottom, true);
        if !side {
            self.win.set_anchor(Edge::Left, true);
            self.win.set_anchor(Edge::Right, true);
        }
        pos.anchor(&self.edge);
        self.bar
            .set_orientation(if side { Vertical } else { Horizontal });
        if side {
            self.win.add_css_class("side-dock")
        } else {
            self.win.remove_css_class("side-dock")
        }
        self.win.set_widget_name(pos.name());
        self.strip
            .set_size_request(if side { 14 } else { 72 }, if side { 72 } else { 14 });
        self.grip
            .set_size_request(if side { 4 } else { 72 }, if side { 72 } else { 4 });
        self.hide_button.set_visible(!p.hide);
        self.hide_button.set_icon_name(match pos {
            Position::Bottom => "go-down-symbolic",
            Position::Left => "go-previous-symbolic",
            Position::Right => "go-next-symbolic",
        });
        if p.hide {
            self.win.set_exclusive_zone(0);
            self.win.set_layer(Layer::Overlay);
        } else {
            self.win.set_layer(Layer::Top);
            self.win.auto_exclusive_zone_enable()
        }
        self.show();
        true
    }
    pub fn show(self: &Rc<Self>) {
        self.edge.set_visible(false);
        self.win.set_visible(true);
        self.arm(3200)
    }
    fn cancel(&self) {
        if let Some(id) = self.timer.take() {
            id.remove()
        }
    }
    fn arm(self: &Rc<Self>, delay: u64) {
        self.cancel();
        if !self.current.get().is_some_and(|c| c.hide)
            || !self.win.is_visible()
            || self.held.get()
            || self.pointer.get()
            || self.touching.get()
        {
            return;
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            let Some(s) = weak.upgrade() else { return };
            s.timer.take();
            if popup_visible(s.win.upcast_ref()) {
                s.arm(650);
                return;
            }
            s.dismiss()
        });
        self.timer.replace(Some(id));
    }
}
#[test]
fn edge_and_settings() {
    assert!(Position::Bottom.inward(6., -35.));
    assert!(!Position::Bottom.inward(0., 12.));
    assert!(!Position::Bottom.inward(66., -21.));
    assert!(!Position::Bottom.inward(0., -6.));
    assert!(Position::Left.inward(30., 3.));
    assert!(Position::Right.inward(-30., 3.));
    assert!(!Position::Right.inward(30., 3.));
    assert!(!Position::Left.inward(2., -30.));
    for position in [Position::Left, Position::Right, Position::Bottom] {
        let raw = json!({"position":position.name(),"auto_hide":false}).to_string();
        let prefs = Preferences::parse(&raw);
        assert_eq!(prefs.position, position);
        assert!(!prefs.hide);
    }
    assert_eq!(Preferences::parse("bad"), Preferences::default());
    assert_eq!(
        Preferences::parse(r#"{"size":"large","auto_hide":true}"#),
        Preferences {
            size: Size::Large,
            position: Position::Bottom,
            hide: true,
        }
    );
}
