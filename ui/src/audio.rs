//! PipeWire's Pulse bridge supplies both default-device state and change events.
use super::*;
use serde_json::Value;
use settings::Settings;
use std::{ffi::OsStr, process::Command};

fn pactl(args: &[&str]) -> Option<Value> {
    let out = Command::new("/usr/bin/timeout")
        .args(["3", "/usr/bin/pactl", "-f", "json"])
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| serde_json::from_slice(&out.stdout).ok())?
}
#[derive(Debug)]
struct Level {
    name: String,
    volume: u32,
    muted: bool,
}
fn level(devices: &Value, default: &str) -> Option<Level> {
    let device = devices.as_array()?.iter().find(|d| d["name"] == default)?;
    let name = match device["active_port"].as_str() {
        Some("[Out] Headphones") => "3.5 毫米耳机",
        Some("[Out] Speaker") => "内置扬声器",
        Some("[In] Mic") => "内置麦克风",
        Some("[In] Headset Mic") => "耳麦麦克风",
        _ => device["description"].as_str()?,
    };
    let max = device["volume"]
        .as_object()?
        .values()
        .filter_map(|c| c["value"].as_u64())
        .max()?;
    Some(Level {
        name: name.to_owned(),
        volume: ((max.min(65536) * 100 + 32768) / 65536) as u32,
        muted: device["mute"].as_bool()?,
    })
}
fn snapshot(kind: &str) -> Option<Level> {
    let info = pactl(&["info"])?;
    let name = info[format!("default_{kind}_name")].as_str()?;
    level(&pactl(&["list", &format!("{kind}s")])?, name)
}

// Serialize key repeats. Only the final read-back is shown when keys arrive in a burst.
pub struct VolumeKeys(async_channel::Sender<&'static str>);
impl VolumeKeys {
    pub fn new(app: &gtk::Application) -> Self {
        let (tx, rx) = async_channel::bounded(10);
        let app = app.clone();
        spawn(async move {
            let mut overlay = None;
            let hide = Rc::new(RefCell::new(None::<glib::SourceId>));
            while let Ok(key) = rx.recv().await {
                let mic = key == "mic";
                let updated = gio::spawn_blocking(move || {
                    let device = if mic {
                        "@DEFAULT_AUDIO_SOURCE@"
                    } else {
                        "@DEFAULT_AUDIO_SINK@"
                    };
                    let mut cmd = Command::new("/usr/bin/timeout");
                    cmd.args(["2", "/usr/bin/wpctl"]);
                    match key {
                        "up" | "down" => cmd.args([
                            "set-volume",
                            "-l",
                            "1.0",
                            device,
                            if key == "up" { "5%+" } else { "5%-" },
                        ]),
                        _ => cmd.args(["set-mute", device, "toggle"]),
                    };
                    cmd.status().is_ok_and(|s| s.success())
                })
                .await
                .unwrap_or(false);
                if updated && !rx.is_empty() {
                    continue;
                }
                let value = if updated {
                    gio::spawn_blocking(move || snapshot(if mic { "source" } else { "sink" }))
                        .await
                        .ok()
                        .flatten()
                } else {
                    while rx.try_recv().is_ok() {}
                    None
                };
                let (window, title, bar, text) = overlay.get_or_insert_with(|| {
                    let window = layer(&app, "clover-volume");
                    window.set_layer(Layer::Overlay);
                    window.set_exclusive_zone(0);
                    window.set_margin(Edge::Bottom, 36);
                    window.connect_map(|w| {
                        if let Some(surface) = w.surface() {
                            surface.set_input_region(&gtk::cairo::Region::create());
                        }
                    });
                    let line = h(12);
                    line.add_css_class("shelf");
                    let title = label("");
                    title.set_max_width_chars(14);
                    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    let bar = gtk::ProgressBar::new();
                    bar.set_width_request(140);
                    bar.set_valign(gtk::Align::Center);
                    let text = label("");
                    text.set_width_chars(5);
                    text.set_xalign(1.);
                    line.append(&title);
                    line.append(&bar);
                    line.append(&text);
                    let outer = h(0);
                    pad(&line, 6);
                    outer.append(&line);
                    window.set_child(Some(&outer));
                    (window, title, bar, text)
                });
                bar.set_visible(value.is_some());
                if let Some(v) = value {
                    title.set_text(&v.name);
                    bar.set_fraction(v.volume as f64 / 100.);
                    bar.set_sensitive(!v.muted);
                    text.set_text(&if v.muted {
                        "静音".into()
                    } else {
                        format!("{}%", v.volume)
                    });
                } else {
                    title.set_text("音频设备不可用");
                    text.set_text("—");
                }
                if let Some(id) = hide.take() {
                    id.remove();
                }
                window.set_visible(true);
                let w = window.clone();
                let pending = hide.clone();
                hide.replace(Some(glib::timeout_add_local_once(
                    Duration::from_millis(1350),
                    move || {
                        pending.take();
                        w.set_visible(false);
                    },
                )));
            }
        });
        Self(tx)
    }
    pub fn press(&self, key: &str) {
        if let Some(key) = ["up", "down", "mute", "mic"]
            .into_iter()
            .find(|k| *k == key)
        {
            let _ = self.0.try_send(key);
        }
    }
}
struct Controls {
    kind: &'static str,
    device: gtk::Label,
    scale: gtk::Scale,
    text: gtk::Label,
    mute: gtk::Button,
    updating: Cell<bool>,
    pending: Cell<u64>,
}
impl Controls {
    fn new(kind: &'static str, page: &gtk::Box, s: Option<&Rc<Settings>>) -> Rc<Self> {
        let input = kind == "source";
        let top = settings::section(if input { "输入" } else { "输出" });
        let device = label("正在读取…");
        device.add_css_class("muted");
        device.set_ellipsize(gtk::pango::EllipsizeMode::End);
        top.append(&device);
        if s.is_some() {
            page.append(&top);
        }
        let line = h(10);
        line.add_css_class("panel");
        line.append(&icon(
            if input {
                "audio-input-microphone-symbolic"
            } else {
                "audio-volume-high-symbolic"
            },
            22,
        ));
        let scale = gtk::Scale::with_range(Horizontal, 0., 100., 1.);
        scale.set_hexpand(true);
        scale.set_tooltip_text(Some(if input {
            "麦克风音量"
        } else {
            "播放音量"
        }));
        scale.set_draw_value(false);
        let text = label("—");
        text.set_width_chars(5);
        let mute = gtk::Button::with_label("静音");
        mute.set_width_request(92);
        line.append(&scale);
        line.append(&text);
        line.append(&mute);
        page.append(&line);
        let c = Rc::new(Self {
            kind,
            device,
            scale,
            text,
            mute,
            updating: Cell::new(false),
            pending: Cell::new(0),
        });
        c.scale.set_sensitive(false);
        c.mute.set_sensitive(false);
        let weak = Rc::downgrade(&c);
        let owner = s.map(Rc::downgrade).unwrap_or_default();
        c.scale.connect_value_changed(move |scale| {
            let Some(c) = weak.upgrade() else { return };
            if c.updating.get() {
                return;
            }
            let value = format!("{:.0}%", scale.value());
            c.text.set_text(&value);
            let n = c.pending.get() + 1;
            c.pending.set(n);
            let owner = owner.clone();
            later(90, move || {
                if c.pending.get() == n {
                    c.change("volume", value, owner)
                }
            });
        });
        let weak = Rc::downgrade(&c);
        let owner = s.map(Rc::downgrade).unwrap_or_default();
        c.mute.connect_clicked(move |_| {
            if let Some(c) = weak.upgrade() {
                c.mute.set_sensitive(false);
                c.change("mute", "toggle".into(), owner.clone())
            }
        });
        c
    }
    fn change(self: &Rc<Self>, op: &'static str, value: String, owner: std::rc::Weak<Settings>) {
        let c = self.clone();
        let target = if self.kind == "sink" {
            "@DEFAULT_SINK@"
        } else {
            "@DEFAULT_SOURCE@"
        };
        let method = format!("set-{}-{op}", self.kind);
        let revision = self.pending.get();
        spawn(async move {
            let ok = gio::spawn_blocking(move || {
                Command::new("/usr/bin/timeout")
                    .args(["3", "/usr/bin/pactl", &method, target, &value])
                    .status()
                    .is_ok_and(|s| s.success())
            })
            .await
            .unwrap_or(false);
            if op == "volume" && revision == c.pending.get() {
                c.pending.set(0)
            }
            if c.scale.is_mapped() {
                if !ok {
                    if let Some(s) = owner.upgrade() {
                        s.message("音频设置未生效，请检查音频服务")
                    } else {
                        launch(&["notify-send", "声音", "音频设置未生效"]);
                    }
                }
                c.refresh().await;
            }
        });
    }
    async fn refresh(&self) {
        let kind = self.kind;
        let data = gio::spawn_blocking(move || snapshot(kind))
            .await
            .ok()
            .flatten();
        self.scale.set_sensitive(data.is_some());
        self.mute.set_sensitive(data.is_some());
        if let Some(v) = data {
            self.device.set_text(&v.name);
            self.mute
                .set_label(if v.muted { "取消静音" } else { "静音" });
            selected(&self.mute, v.muted);
            if self.pending.get() == 0 {
                self.updating.set(true);
                self.scale.set_value(v.volume as f64);
                self.text.set_text(&format!("{}%", v.volume));
                self.updating.set(false);
            }
        } else {
            self.device.set_text("设备不可用");
            self.text.set_text("—");
        }
    }
}
pub fn page(s: &Rc<Settings>, page: &gtk::Box) {
    page.append(&settings::heading("声音"));
    page.append(&controls(Some(s)));
}

pub fn controls(s: Option<&Rc<Settings>>) -> gtk::Box {
    let content = v(12);
    let output = Controls::new("sink", &content, s);
    let input = s.map(|s| Controls::new("source", &content, Some(s)));
    let active = Rc::new(RefCell::new(None::<gio::Subprocess>));
    let current = active.clone();
    content.connect_unmap(move |_| {
        if let Some(child) = current.take() {
            child.force_exit();
        }
    });
    content.connect_map(move |_| {
        active.replace(watch(output.clone(), input.clone()));
    });
    content
}
fn watch(output: Rc<Controls>, input: Option<Rc<Controls>>) -> Option<gio::Subprocess> {
    let listener = owned_pipe();
    listener.setenv("LC_ALL", "C", true);
    let process = listener
        .spawn(&[OsStr::new("/usr/bin/pactl"), OsStr::new("subscribe")])
        .ok();
    let subscription = process.clone();
    spawn(async move {
        output.refresh().await;
        if let Some(input) = &input {
            input.refresh().await;
        }
        let Some(child) = subscription else { return };
        let stream = gio::DataInputStream::new(&child.stdout_pipe().unwrap());
        while let Ok(Some(bytes)) = stream.read_line_future(glib::Priority::DEFAULT).await {
            let event = String::from_utf8_lossy(&bytes);
            if event.contains(" on sink ")
                || event.contains(" on server ")
                || event.contains(" on card ")
            {
                output.refresh().await;
            }
            if event.contains(" on source ")
                || event.contains(" on server ")
                || event.contains(" on card ")
            {
                if let Some(input) = &input {
                    input.refresh().await;
                }
            }
        }
    });
    process
}
#[test]
fn built_in_speaker_is_not_headphones() {
    let devices = serde_json::json!([
        {"name":"output","active_port":"[Out] Speaker","mute":false,"volume":{"front-left":{"value":49152},"front-right":{"value":49152}}}
    ]);
    let level = level(&devices, "output").unwrap();
    assert_eq!(level.name, "内置扬声器");
    assert_eq!(level.volume, 75);
    assert!(!level.muted);
}

#[test]
fn output_level() {
    let devices = serde_json::json!([{"name":"default","active_port":"[Out] Headphones","mute":true,"volume":{"left":{"value":0},"right":{"value":26214}}}]);
    let level = level(&devices, "default").unwrap();
    assert!(level.muted);
    assert_eq!(level.volume, 40);
    assert_eq!(level.name, "3.5 毫米耳机");
}
