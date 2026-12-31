use gtk::{
    gio, glib,
    prelude::*,
    Orientation::{Horizontal, Vertical},
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
mod about;
mod audio;
mod background;
mod bluetooth;
#[cfg(feature = "experimental-voice")]
mod call_audio;
mod camera;
mod desktop;
mod dock;
mod hotspot;
mod icons;
mod keyboard;
mod mouse;
mod network;
mod pdu;
#[cfg(feature = "experimental-voice")]
mod phone;
mod placement;
mod power;
mod qrtr;
mod settings;
mod shelf;
mod sms;
mod speech;
mod t9;
#[cfg(feature = "experimental-voice")]
mod telephony;
mod tray;
mod voice;
mod wayland;
mod wms;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--verify") {
        assert_eq!(gtk::major_version(), 4);
        assert!(gtk::minor_version() >= 12);
        println!(
            "Clover {} · GTK 4.{}",
            env!("CARGO_PKG_VERSION"),
            gtk::minor_version()
        );
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("enable-voice-autounlock") {
        if let Err(e) = glib::MainContext::default().block_on(voice::enable_auto()) {
            eprintln!("{e}");
            std::process::exit(1)
        }
        println!("已启用语音自动解锁");
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("verify-voice") {
        if !glib::MainContext::default().block_on(voice::verify_selected()) {
            eprintln!("语音配置不可用，请检查密钥或解锁语音密钥环");
            std::process::exit(1);
        }
        println!("语音密钥环读回与配置检查通过，未联网");
        return;
    }
    std::env::set_var("GDK_BACKEND", "wayland");
    std::env::set_var("GSK_RENDERER", "cairo");
    let role = std::env::args().nth(1).unwrap_or_default();
    glib::set_application_name(if role == "sms" { "短信" } else { "Clover" });
    let id = match role.as_str() {
        "settings" => "org.clover.Settings",
        "touch-check" => "org.clover.Touch",
        "camera" => "org.clover.Camera",
        "sms" => "org.clover.Messages",
        #[cfg(feature = "experimental-voice")]
        "phone" => "org.clover.Phone",
        _ => "org.clover.Dock",
    };
    let app = gtk::Application::builder()
        .application_id(id)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_startup(|_| {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(include_str!("style.css"));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &provider,
            600,
        );
    });
    let dock = RefCell::new(None);
    if matches!(id, "org.clover.Dock" | "org.clover.Settings") {
        app.connect_window_added(|_, win| {
            win.connect_realize(|win| {
                let Some(clock) = win.frame_clock() else {
                    return;
                };
                let guard = Rc::new(RefCell::new(None));
                let start = guard.clone();
                clock.connect_before_paint(move |_| {
                    start.replace(placement::during_layout());
                });
                clock.connect_after_paint(move |_| {
                    guard.take();
                });
            });
        });
    }
    let settings = Rc::new(RefCell::new(None));
    if role == "settings" {
        // Keep loaded libraries briefly, never a closed page or its controls.
        app.set_inactivity_timeout(20_000);
        let windows = settings.clone();
        app.connect_window_removed(move |application, win| {
            if windows
                .borrow()
                .as_ref()
                .is_some_and(|s: &Rc<settings::Settings>| s.win.upcast_ref::<gtk::Window>() == win)
            {
                windows.take();
                // Release even the reclaimable library pages immediately on
                // memory-constrained systems. Never retain a window for caching.
                if !can_keep_settings(&read("/proc/meminfo")) {
                    application.set_inactivity_timeout(0);
                }
            }
        });
        let show = gio::SimpleAction::new("show-page", Some(glib::VariantTy::STRING));
        let weak = app.downgrade();
        let windows = settings.clone();
        show.connect_activate(move |_, value| {
            if let (Some(a), Some(page)) = (weak.upgrade(), value.and_then(|v| v.str())) {
                show_settings(&a, &windows, page);
            }
        });
        app.add_action(&show);
    }
    let messages = RefCell::new(None);
    app.connect_command_line(move |a, line| {
        let args = line.arguments();
        let arg = |n: usize| args.get(n).and_then(|x| x.to_str()).unwrap_or("");
        match arg(1) {
            "settings" => show_settings(a, &settings, arg(2)),
            "touch-check" => touch(a),
            "camera" => camera::open(a),
            #[cfg(feature = "experimental-voice")]
            "phone" => phone::open(a),
            "sms" => messages
                .borrow_mut()
                .get_or_insert_with(|| sms::app::Messages::new(a))
                .present(),
            action => {
                let mut desktop = dock.borrow_mut();
                let d = desktop.get_or_insert_with(|| dock::Dock::new(a));
                d.action(action, arg(2))
            }
        }
        glib::ExitCode::SUCCESS
    });
    app.run();
}

fn can_keep_settings(meminfo: &str) -> bool {
    meminfo
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .is_some_and(|kb| kb >= 512 * 1024)
}

#[test]
fn settings_cache_requires_headroom() {
    assert!(can_keep_settings(
        "MemFree: 500 kB\nMemAvailable:  524288 kB"
    ));
    assert!(!can_keep_settings("MemAvailable: 400000 kB"));
    assert!(!can_keep_settings("MemFree: 990000 kB"));
}

fn show_settings(
    a: &gtk::Application,
    windows: &RefCell<Option<Rc<settings::Settings>>>,
    page: &str,
) {
    let _placement = placement::during_layout();
    let window = windows
        .borrow_mut()
        .get_or_insert_with(|| settings::Settings::new(a))
        .clone();
    window.open(page);
}

fn h(gap: i32) -> gtk::Box {
    gtk::Box::new(Horizontal, gap)
}
fn v(gap: i32) -> gtk::Box {
    gtk::Box::new(Vertical, gap)
}
fn pad(w: &impl IsA<gtk::Widget>, n: i32) {
    w.set_margin_start(n);
    w.set_margin_end(n);
    w.set_margin_top(n);
    w.set_margin_bottom(n);
}
fn clear(w: &gtk::Box) {
    while let Some(c) = w.first_child() {
        w.remove(&c)
    }
}
fn label(s: &str) -> gtk::Label {
    gtk::Label::builder().label(s).xalign(0.).build()
}
fn stretch(s: &str) -> gtk::Label {
    let l = label(s);
    l.set_hexpand(true);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l
}
fn icon(name: &str, size: i32) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .pixel_size(size)
        .build()
}
fn button(title: &str, cb: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.connect_clicked(move |_| cb());
    b
}
fn tile(symbol: &str, title: &str, cb: impl Fn() + 'static) -> gtk::Button {
    let row = h(12);
    row.append(&icon(symbol, 21));
    row.append(&stretch(title));
    let b = button(title, cb);
    b.set_child(Some(&row));
    b
}
fn selected(w: &impl IsA<gtk::Widget>, on: bool) {
    if on {
        w.add_css_class("selected")
    } else {
        w.remove_css_class("selected")
    }
}
// Stop preview and subscription helpers even if their UI exits before unmap.
fn owned_pipe() -> gio::SubprocessLauncher {
    let listener = gio::SubprocessLauncher::new(gio::SubprocessFlags::STDOUT_PIPE);
    #[cfg(target_os = "linux")]
    {
        let parent = std::process::id() as libc::pid_t;
        // Runs between fork and exec. Only issue syscalls here.
        listener.set_child_setup(move || unsafe {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) != 0
                || libc::getppid() != parent
            {
                libc::_exit(1);
            }
        });
    }
    listener
}
fn launch(args: &[&str]) {
    let launcher = gio::SubprocessLauncher::new(gio::SubprocessFlags::NONE);
    launcher.unsetenv("GSK_RENDERER");
    if let Err(e) = launcher.spawn(&args.iter().map(std::ffi::OsStr::new).collect::<Vec<_>>()) {
        eprintln!("{}: {e}", args[0]);
        if args[0] != "notify-send" {
            launch(&["notify-send", "无法打开应用", args[0]])
        }
    }
}
// Launch the same UI build as the current Dock, including during per-user updates.
fn launch_ui(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        // The installed launcher can activate an existing Settings window without
        // loading a second copy of GTK. Keep private development builds isolated.
        if args.first() == Some(&"settings")
            && std::fs::canonicalize("/usr/local/lib/clover/clover-ui")
                .as_ref()
                .ok()
                == Some(&exe)
            && std::path::Path::new("/usr/local/bin/clover-settings").is_file()
        {
            launch(&[
                "/usr/local/bin/clover-settings",
                args.get(1).copied().unwrap_or(""),
            ]);
            return;
        }
        let mut cmd = vec![exe.to_str().unwrap_or("/usr/local/lib/clover/clover-ui")];
        cmd.extend_from_slice(args);
        launch(&cmd);
    }
}
fn read(path: impl AsRef<std::path::Path>) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}
fn config(name: &str) -> std::path::PathBuf {
    glib::user_config_dir().join("clover").join(name)
}
fn route() -> &'static str {
    let data = read("/proc/net/route");
    let dev = data
        .lines()
        .filter_map(|l| {
            let r = l.split_whitespace().collect::<Vec<_>>();
            if r.get(1) != Some(&"00000000") {
                return None;
            }
            Some((r.get(6)?.parse::<u32>().ok()?, r[0]))
        })
        .min()
        .map(|r| r.1)
        .unwrap_or("");
    match dev {
        "" => "离线",
        "clover4g" => "4G",
        s if s.starts_with("wl") => "Wi-Fi",
        _ => "有线",
    }
}
fn spawn(f: impl std::future::Future<Output = ()> + 'static) {
    glib::MainContext::default().spawn_local(f);
}
fn later(ms: u64, f: impl FnOnce() + 'static) {
    glib::timeout_add_local_once(Duration::from_millis(ms), f);
}
fn layer(a: &gtk::Application, name: &str) -> gtk::ApplicationWindow {
    let win = gtk::ApplicationWindow::builder()
        .application(a)
        .decorated(false)
        .resizable(false)
        .build();
    win.add_css_class("layer");
    win.init_layer_shell();
    win.set_namespace(Some(name));
    win.set_layer(Layer::Top);
    win.set_keyboard_mode(KeyboardMode::None);
    win.set_anchor(Edge::Bottom, true);
    win.auto_exclusive_zone_enable();
    win
}
fn touch(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("触控检测")
        .decorated(false)
        .build();
    let area = gtk::DrawingArea::new();
    let point = Rc::new(Cell::new(0));
    let targets = [(0.12, 0.14), (0.88, 0.14), (0.12, 0.86)];
    let current = point.clone();
    area.set_draw_func(move |_, c, w, h| {
        let (w, h) = (w as f64, h as f64);
        c.set_source_rgb(0.06, 0.16, 0.22);
        let _ = c.paint();
        c.set_source_rgb(1., 1., 1.);
        c.select_font_face(
            "Noto Sans SC",
            gtk::cairo::FontSlant::Normal,
            gtk::cairo::FontWeight::Normal,
        );
        c.set_font_size(30.);
        let s = format!("请轻点圆心    {} / 3", current.get() + 1);
        if let Ok(e) = c.text_extents(&s) {
            c.move_to((w - e.width()) / 2., h / 2.);
            let _ = c.show_text(&s);
        }
        let (x, y) = targets[current.get()];
        c.set_source_rgb(0.27, 0.9, 0.72);
        c.set_line_width(5.);
        for r in [44., 10.] {
            c.arc(w * x, h * y, r, 0., std::f64::consts::TAU);
            if r > 10. {
                let _ = c.stroke();
            } else {
                let _ = c.fill();
            }
        }
    });
    let tap = gtk::GestureClick::new();
    let weak = win.downgrade();
    tap.connect_released(move |g, _, x, y| {
        let Some(w) = g.widget() else { return };
        let i = point.get();
        let (tx, ty) = targets[i];
        if (x - tx * w.width() as f64).hypot(y - ty * w.height() as f64) > 52. {
            return;
        }
        if i == 2 {
            if let Some(win) = weak.upgrade() {
                win.close()
            }
        } else {
            point.set(i + 1);
            w.queue_draw()
        }
    });
    let esc = gtk::EventControllerKey::new();
    let weak = win.downgrade();
    esc.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(w) = weak.upgrade() {
                w.close()
            }
        }
        glib::Propagation::Proceed
    });
    win.add_controller(esc);
    area.add_controller(tap);
    win.set_child(Some(&area));
    win.fullscreen();
    win.present();
    let weak = win.downgrade();
    later(300000, move || {
        if let Some(w) = weak.upgrade() {
            w.close()
        }
    });
}
