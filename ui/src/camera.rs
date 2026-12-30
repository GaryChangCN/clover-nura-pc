//! Use libcamera for the two onboard sensors and PipeWire for other webcams.
use super::*;
use gtk::gdk;
use serde_json::Value;
use std::{ffi::OsStr, process::Command};

const W: usize = 960;
const H: usize = 720;
const SIZE: usize = W * H * 3;
const CAPS: &str = "video/x-raw,format=RGB,width=960,height=720,pixel-aspect-ratio=1/1";
#[derive(Debug, PartialEq)]
enum Source {
    PipeWire(u64),
    Rear(String),
    Front(String),
}

const REAR: &str = "后置摄像头";
const FRONT: &str = "前置摄像头";

fn sensor(id: &str) -> Option<(Source, String)> {
    let path = id.strip_prefix("/base/").or_else(|| id.strip_prefix('/'))?;
    match path {
        "soc@0/cci@ca0c000/i2c-bus@0/camera@36" => Some((Source::Rear(id.into()), REAR.into())),
        "soc@0/cci@ca0c000/i2c-bus@1/camera@18" => Some((Source::Front(id.into()), FRONT.into())),
        _ => None,
    }
}

impl Source {
    fn pipeline(&self) -> (&'static str, String, &'static str) {
        // Smaller OV13855 modes time out on Clover. Select the working mode
        // before scaling, so downstream 960 × 720 caps cannot select it again.
        match self {
            Self::Rear(id) => (
                "libcamerasrc",
                format!("camera-name={id}"),
                "video/x-raw,width=2112,height=1568",
            ),
            Self::Front(id) => (
                "libcamerasrc",
                format!("camera-name={id}"),
                "video/x-raw,width=960,height=720",
            ),
            Self::PipeWire(serial) => (
                "pipewiresrc",
                format!("target-object={serial}"),
                "video/x-raw",
            ),
        }
    }
}

// Enumeration order changes across boots and when a video client disconnects.
fn ordered(mut list: Vec<(Source, String)>) -> Vec<(Source, String)> {
    list.sort_by_key(|(_, name)| match name.as_str() {
        REAR => 0,
        FRONT => 1,
        _ => 2,
    });
    list
}

fn devices(data: &Value) -> Vec<(Source, String)> {
    let list = data
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|obj| {
            let p = &obj["info"]["props"];
            if obj["type"] != "PipeWire:Interface:Node" || p["media.class"] != "Video/Source" {
                return None;
            }
            let libcamera =
                p["device.api"] == "libcamera" || p["factory.name"] == "api.libcamera.source";
            if !libcamera && p["device.api"] != "v4l2" {
                return None;
            }
            for key in [
                "node.description",
                "node.name",
                "device.bus-path",
                "api.v4l2.cap.driver",
                "api.v4l2.cap.card",
            ] {
                let value = p[key].as_str().unwrap_or_default().to_ascii_lowercase();
                if value.contains("venus") || (!libcamera && value.contains("camss")) {
                    return None;
                }
            }
            if libcamera {
                if let Some(camera) = p["api.libcamera.path"].as_str().and_then(sensor) {
                    return Some(camera);
                }
            }
            let name = match p["api.libcamera.location"].as_str() {
                Some("front") => FRONT,
                Some("back") => REAR,
                _ => p["node.description"].as_str().unwrap_or("摄像头"),
            };
            Some((
                Source::PipeWire(p["object.serial"].as_u64()?),
                name.to_owned(),
            ))
        })
        .collect();
    ordered(list)
}
// Some WirePlumber profiles do not publish libcamera nodes. Only pass
// enumerated Clover firmware paths to the GStreamer pipeline in this case.
fn sensors(text: &str) -> Vec<(Source, String)> {
    let mut list = vec![];
    for line in text.lines() {
        let Some((_, id)) = line
            .trim()
            .strip_suffix(')')
            .and_then(|s| s.rsplit_once(" ("))
        else {
            continue;
        };
        if let Some(camera) = sensor(id) {
            list.push(camera);
        }
    }
    ordered(list)
}
fn discover() -> Option<Vec<(Source, String)>> {
    let out = Command::new("/usr/bin/timeout")
        .args(["4", "/usr/bin/pw-dump"])
        .output()
        .ok()
        .filter(|p| p.status.success());
    let list = out
        .and_then(|p| serde_json::from_slice(&p.stdout).ok())
        .map(|data| devices(&data));
    if list.as_ref().is_some_and(|v| !v.is_empty()) {
        return list;
    }
    if let Ok(cam) = Command::new("/usr/bin/timeout")
        .args(["4", "cam", "-l"])
        .output()
    {
        if cam.status.success() {
            let direct = sensors(&String::from_utf8_lossy(&cam.stdout));
            if !direct.is_empty() {
                return Some(direct);
            }
        }
    }
    list
}
struct Camera {
    picture: gtk::Picture,
    note: gtk::Label,
    shutter: gtk::Button,
    switch: gtk::Button,
    stream: RefCell<Option<gio::Subprocess>>,
    index: Cell<usize>,
    revision: Cell<u64>,
    frame: RefCell<Option<gdk::MemoryTexture>>,
}
impl Camera {
    fn stop(&self) {
        self.revision.set(self.revision.get() + 1);
        if let Some(child) = self.stream.take() {
            child.force_exit()
        }
        self.frame.take();
        self.picture.set_paintable(gdk::Paintable::NONE);
        self.shutter.set_sensitive(false);
    }
    fn pause(&self) {
        self.stop();
        self.note.set_text("预览已暂停，点“重试”重新打开镜头");
    }
    fn start(self: &Rc<Self>) {
        self.stop();
        let rev = self.revision.get();
        self.switch.set_visible(false);
        self.note.set_text("正在查找摄像头…");
        let c = self.clone();
        spawn(async move {
            let list = gio::spawn_blocking(discover).await.ok().flatten();
            if rev != c.revision.get() {
                return;
            }
            let Some(list) = list else {
                c.note.set_text("无法连接视频服务，请重试");
                return;
            };
            if list.is_empty() {
                c.note.set_text("系统尚未识别摄像头");
                return;
            }
            let (source, title) = &list[c.index.get() % list.len()];
            c.switch.set_visible(list.len() > 1);
            c.note.set_text("正在打开摄像头…");
            let (element, target, input) = source.pipeline();
            let args = [
                "gst-launch-1.0",
                "-q",
                element,
                &target,
                "!",
                input,
                "!",
                "videorate",
                "max-rate=12",
                "!",
                "videoconvertscale",
                "add-borders=true",
                "!",
                CAPS,
                "!",
                "fdsink",
                "fd=1",
                "sync=false",
            ];
            let Ok(child) = owned_pipe().spawn(&args.map(OsStr::new)) else {
                c.note.set_text("未安装相机预览组件");
                return;
            };
            let reader = child.stdout_pipe().unwrap();
            c.stream.replace(Some(child));
            let weak = Rc::downgrade(&c);
            later(6500, move || {
                if let Some(c) = weak
                    .upgrade()
                    .filter(|c| c.revision.get() == rev && c.frame.borrow().is_none())
                {
                    c.stop();
                    c.note.set_text("摄像头没有返回画面，请重试");
                }
            });
            while let Ok((data, SIZE, None)) = reader
                .read_all_future(vec![0u8; SIZE], glib::Priority::DEFAULT)
                .await
            {
                if c.revision.get() != rev {
                    return;
                }
                let image = gdk::MemoryTexture::new(
                    W as i32,
                    H as i32,
                    gdk::MemoryFormat::R8g8b8,
                    &glib::Bytes::from_owned(data),
                    W * 3,
                );
                c.picture.set_paintable(Some(&image));
                if c.frame.replace(Some(image)).is_none() {
                    c.note.set_text(title);
                    c.shutter.set_sensitive(true);
                }
            }
            if c.revision.get() == rev {
                c.stop();
                c.note.set_text("预览中断，请检查设备后重试");
            }
        });
    }
    fn shoot(self: &Rc<Self>) {
        let Some(image) = self.frame.borrow().clone() else {
            return;
        };
        let dir = glib::user_special_dir(glib::UserDirectory::Pictures)
            .unwrap_or_else(|| glib::home_dir().join("Pictures"));
        let file = format!("Clover-{}.png", glib::real_time());
        let path = dir.join(&file);
        self.note.set_text("正在保存…");
        self.shutter.set_sensitive(false);
        let rev = self.revision.get();
        let weak = Rc::downgrade(self);
        let bytes = image.save_to_png_bytes();
        spawn(async move {
            let ok = gio::spawn_blocking(move || {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                std::fs::create_dir_all(dir)?;
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path)?;
                if let Err(err) = f.write_all(&bytes) {
                    let _ = std::fs::remove_file(path);
                    return Err(err);
                }
                Ok::<(), std::io::Error>(())
            })
            .await
            .is_ok_and(|r| r.is_ok());
            let Some(c) = weak.upgrade().filter(|c| c.revision.get() == rev) else {
                return;
            };
            c.shutter.set_sensitive(true);
            if ok {
                c.note.set_text("已保存到图片文件夹")
            } else {
                c.note.set_text("无法保存，请检查图片文件夹和剩余空间")
            }
        });
    }
}
// Notify an existing camera instance without starting one on a blank screen.
pub fn pause_preview() {
    let Some(bus) = gio::Application::default().and_then(|a| a.dbus_connection()) else {
        return;
    };
    spawn(async move {
        let args = (
            "pause",
            Vec::<glib::Variant>::new(),
            std::collections::HashMap::<String, glib::Variant>::new(),
        )
            .to_variant();
        let _ = bus
            .call_future(
                Some("org.clover.Camera"),
                "/org/clover/Camera",
                "org.freedesktop.Application",
                "ActivateAction",
                Some(&args),
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                1200,
            )
            .await;
    });
}
pub fn open(app: &gtk::Application) {
    if let Some(win) = app.active_window() {
        win.unminimize();
        win.present();
        return;
    }
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("相机")
        .default_width(700)
        .default_height(560)
        .build();
    let header = gtk::HeaderBar::new();
    header.set_decoration_layout(Some(":minimize,maximize,close"));
    win.set_titlebar(Some(&header));
    let root = v(12);
    pad(&root, 16);
    let c = Rc::new(Camera {
        picture: gtk::Picture::builder()
            .vexpand(true)
            .hexpand(true)
            .can_shrink(true)
            .build(),
        note: stretch(""),
        shutter: settings::primary("拍照"),
        switch: gtk::Button::with_label("切换镜头"),
        stream: Default::default(),
        frame: Default::default(),
        index: Cell::new(0),
        revision: Cell::new(0),
    });
    c.picture.add_css_class("panel");
    root.append(&c.picture);
    let bar = h(8);
    bar.append(&c.note);
    let weak = Rc::downgrade(&c);
    bar.append(&button("重试", move || {
        if let Some(c) = weak.upgrade() {
            c.start()
        }
    }));
    let weak = Rc::downgrade(&c);
    c.switch.connect_clicked(move |_| {
        if let Some(c) = weak.upgrade() {
            c.index.set(c.index.get() + 1);
            c.start()
        }
    });
    bar.append(&c.switch);
    let weak = Rc::downgrade(&c);
    c.shutter.connect_clicked(move |_| {
        if let Some(c) = weak.upgrade() {
            c.shoot()
        }
    });
    c.shutter.set_width_request(100);
    for (name, accel, button) in [
        ("switch", "<Control>Tab", &c.switch),
        ("shoot", "<Control>s", &c.shutter),
    ] {
        let action = gio::SimpleAction::new(name, None);
        let weak = button.downgrade();
        action.connect_activate(move |_, _| {
            if let Some(button) = weak
                .upgrade()
                .filter(|b| b.is_visible() && b.is_sensitive())
            {
                button.emit_clicked();
            }
        });
        win.add_action(&action);
        app.set_accels_for_action(&format!("win.{name}"), &[accel]);
    }
    bar.append(&c.shutter);
    root.append(&bar);
    win.set_child(Some(&root));
    let pause = gio::SimpleAction::new("pause", None);
    let weak = Rc::downgrade(&c);
    pause.connect_activate(move |_, _| {
        if let Some(c) = weak.upgrade() {
            c.pause()
        }
    });
    app.add_action(&pause);
    let weak = Rc::downgrade(&c);
    win.connect_suspended_notify(move |window| {
        if window.is_suspended() {
            if let Some(c) = weak.upgrade() {
                c.pause()
            }
        }
    });
    let start = c.clone();
    win.connect_map(move |_| start.start());
    win.connect_unmap(move |_| c.stop());
    win.present();
}

#[test]
fn excludes_codecs_and_monitors() {
    let data = serde_json::json!([
        {"type":"PipeWire:Interface:Device","info":{"props":{"media.class":"Video/Device","device.api":"v4l2","object.serial":1}}},
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"v4l2","node.description":"qcom-venus-decoder","object.serial":2}}},
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"v4l2","node.name":"v4l2.ca00020.camss","object.serial":4}}},
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"libcamera","object.serial":3}}}
    ]);
    assert_eq!(devices(&data), vec![(Source::PipeWire(3), "摄像头".into())]);
}

#[test]
fn clover_sensor_paths_only() {
    let rear = "/base/soc@0/cci@ca0c000/i2c-bus@0/camera@36";
    let front = "/base/soc@0/cci@ca0c000/i2c-bus@1/camera@18";
    let front_first =
        format!("1: Internal front camera ({front})\n2: Internal back camera ({rear})");
    let output = format!("Available cameras:\n1: Back ({rear})\n2: Front ({front})\n3: Other (/dev/video0)\n4: Malformed ({rear} ! fakesink)");
    assert_eq!(sensors(&front_first), sensors(&output));
    assert_eq!(
        sensors(&output),
        vec![
            (Source::Rear(rear.into()), "后置摄像头".into()),
            (Source::Front(front.into()), "前置摄像头".into()),
        ]
    );
}

#[test]
fn onboard_capture_modes_follow_firmware_paths() {
    let rear = "/base/soc@0/cci@ca0c000/i2c-bus@0/camera@36";
    let front = "/base/soc@0/cci@ca0c000/i2c-bus@1/camera@18";
    let data = serde_json::json!([
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"libcamera","api.libcamera.path":front,"object.serial":1}}},
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"libcamera","api.libcamera.path":rear,"object.serial":2}}}
    ]);
    let cameras = devices(&data);
    assert_eq!(
        cameras[0].0.pipeline(),
        (
            "libcamerasrc",
            format!("camera-name={rear}"),
            "video/x-raw,width=2112,height=1568"
        )
    );
    assert_eq!(
        cameras[1].0.pipeline(),
        (
            "libcamerasrc",
            format!("camera-name={front}"),
            "video/x-raw,width=960,height=720"
        )
    );
}

#[test]
fn wireplumber_sensor_and_raw_receiver() {
    let data = serde_json::json!([
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","factory.name":"api.libcamera.source","api.libcamera.location":"back","object.serial":7}}},
        {"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Video/Source","device.api":"v4l2","api.v4l2.cap.driver":"qcom-camss","object.serial":8}}}
    ]);
    assert_eq!(
        devices(&data),
        vec![(Source::PipeWire(7), "后置摄像头".into())]
    );
}
