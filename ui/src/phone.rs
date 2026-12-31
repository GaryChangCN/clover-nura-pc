//! The Dock watches unsolicited VOICE indications. Only an active call needs
//! periodic reconciliation, including recovery from a missed end indication.
use super::*;
use crate::{
    call_audio::Bridge,
    qrtr::Client,
    telephony::{self as tel, Call},
};
use std::{
    io::Result,
    sync::mpsc::{self, RecvTimeoutError},
};

pub fn listen(ctl: wayland::Control) {
    if !call_audio::available() {
        return;
    }
    let (tx, rx) = async_channel::bounded(1);
    spawn(async move {
        while rx.recv().await.is_ok() {
            ctl.send(wayland::Request::Wake);
            launch_ui(&["phone", "incoming"]);
        }
    });
    let _ = std::thread::Builder::new()
        .name("incoming-call".into())
        .spawn(move || {
            let mut delay = 2;
            while !tx.is_closed() {
                if tel::watch(|| {
                    !matches!(tx.try_send(()), Err(async_channel::TrySendError::Closed(_)))
                })
                .is_ok()
                {
                    break;
                }
                std::thread::sleep(Duration::from_secs(delay));
                delay = (delay * 2).min(120);
            }
        });
}
enum Action {
    Refresh,
    Dial(String),
    Answer(Call),
    End(Call),
}
struct Status {
    call: Option<Call>,
    message: String,
    ready: bool,
    automatic: bool,
}
fn worker(rx: mpsc::Receiver<Action>, tx: async_channel::Sender<Status>) {
    let mut bridge = None;
    let mut client = None;
    let mut active = false;
    let mut error_count = 0;
    loop {
        let mut automatic = false;
        let command = if active {
            match rx.recv_timeout(Duration::from_millis(850)) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(_) => {
                    automatic = true;
                    Action::Refresh
                }
            }
        } else if let Ok(c) = rx.recv() {
            c
        } else {
            break;
        };
        let mut warn = None;
        let changing = !matches!(command, Action::Refresh);
        let result = (|| -> Result<Vec<Call>> {
            if client.is_none() {
                client = Some(Client::connect(9)?);
            }
            let c = client.as_mut().unwrap();
            let mut prepare = || -> Result<()> {
                if !wms::voice_registered()? {
                    return Err(std::io::Error::other("IMS 语音未注册"));
                }
                if bridge.is_none() {
                    bridge = Some(Bridge::open()?);
                }
                Ok(())
            };
            let operation = match command {
                Action::Refresh => Ok(()),
                Action::Dial(n) => prepare().and_then(|_| tel::dial(c, &n).map(|_| ())),
                Action::Answer(x) => prepare().and_then(|_| tel::control(c, &x, true)),
                Action::End(x) => tel::control(c, &x, false),
            };
            if let Err(e) = operation {
                warn = Some(format!("操作失败 · {e}"))
            }
            tel::list(c)
        })();
        let status = match result {
            Ok(calls) => {
                error_count = 0;
                let call = calls.into_iter().next();
                let was_active = active;
                active = call.is_some();
                if !active || call.as_ref().is_some_and(|x| x.incoming()) {
                    bridge = None;
                }
                let blocked = call_audio::unavailable_reason();
                let state = match call.as_ref() {
                    Some(x) if x.incoming() => "来电",
                    Some(x) if x.state == 3 && bridge.is_none() => "通话中 · 音频未连接",
                    Some(x) => match x.state {
                        1 | 4 => "正在拨号…",
                        3 => "通话中 · 免提",
                        5 => "等待接听…",
                        6 => "通话保持",
                        8 => "正在挂断…",
                        _ => "正在连接…",
                    },
                    None if blocked.is_some() => blocked.unwrap(),
                    None if was_active => "通话已结束",
                    None => "VoLTE · 使用内置扬声器和麦克风",
                };
                Status {
                    call,
                    message: warn.unwrap_or_else(|| state.into()),
                    ready: blocked.is_none(),
                    automatic,
                }
            }
            Err(_) => {
                client = None;
                active |= changing;
                error_count += 1;
                if error_count >= 3 {
                    active = false;
                    bridge = None;
                }
                Status {
                    call: None,
                    message: "无法确认通话状态，请刷新".into(),
                    ready: false,
                    automatic,
                }
            }
        };
        if tx.send_blocking(status).is_err() {
            break;
        }
    }
}

pub fn open(app: &gtk::Application) {
    if let Some(win) = app.active_window() {
        win.present();
        app.activate_action("refresh-call", None);
        return;
    }
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title("电话")
        .default_width(356)
        .build();
    win.add_css_class("phone");
    let panel = v(12);
    pad(&panel, 20);
    let header = h(10);
    header.append(&icon("call-start-symbolic", 20));
    let heading = stretch("电话");
    heading.add_css_class("title-3");
    header.append(&heading);
    let reload = gtk::Button::from_icon_name("view-refresh-symbolic");
    reload.set_tooltip_text(Some("刷新通话状态"));
    header.append(&reload);
    panel.append(&header);
    let number = gtk::Entry::builder()
        .placeholder_text("输入号码")
        .max_length(16)
        .input_purpose(gtk::InputPurpose::Phone)
        .build();
    gtk::prelude::EditableExt::set_alignment(&number, 0.5);
    panel.append(&number);
    let info = gtk::Label::new(Some("正在检查通话状态…"));
    info.set_wrap(true);
    info.set_max_width_chars(30);
    panel.append(&info);
    let keys = gtk::Grid::builder()
        .column_homogeneous(true)
        .column_spacing(8)
        .row_spacing(8)
        .build();
    for (i, key) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "+", "0", "⌫"]
        .iter()
        .copied()
        .enumerate()
    {
        let entry = number.clone();
        let b = button(key, move || {
            let mut s = entry.text().to_string();
            if key == "⌫" {
                s.pop();
            } else if key != "+" || s.is_empty() {
                s.push_str(key)
            }
            entry.set_text(&s);
            entry.set_position(-1)
        });
        b.set_height_request(48);
        keys.attach(&b, i as i32 % 3, i as i32 / 3, 1, 1)
    }
    panel.append(&keys);
    let actions = h(10);
    actions.set_homogeneous(true);
    let start = gtk::Button::with_label("拨打");
    start.add_css_class("suggested-action");
    let stop = gtk::Button::with_label("挂断");
    stop.add_css_class("destructive-action");
    start.set_sensitive(false);
    stop.set_visible(false);
    for b in [&start, &stop] {
        b.set_height_request(46);
        actions.append(b)
    }
    panel.append(&actions);
    win.set_child(Some(&panel));
    let (send, recv) = mpsc::channel();
    let (tx, rx) = async_channel::bounded(2);
    std::thread::spawn(move || worker(recv, tx));
    let current = Rc::new(RefCell::new(None::<Call>));
    let busy = Rc::new(Cell::new(false));
    let ready = Rc::new(Cell::new(false));
    let update = {
        let start = start.downgrade();
        let number = number.downgrade();
        let ready = ready.clone();
        let current = current.clone();
        move || {
            if let (Some(b), Some(n)) = (start.upgrade(), number.upgrade()) {
                b.set_sensitive(
                    ready.get()
                        && current
                            .borrow()
                            .as_ref()
                            .map_or_else(|| tel::valid(&n.text()), Call::incoming),
                );
            }
        }
    };
    number.connect_changed({
        let update = update.clone();
        move |_| update()
    });
    let submit = {
        let busy = busy.clone();
        let panel = panel.downgrade();
        move |cmd| {
            if busy.replace(true) {
                return;
            }
            if let Some(p) = panel.upgrade() {
                p.set_sensitive(false)
            }
            let _ = send.send(cmd);
        }
    };
    let refresh = gio::SimpleAction::new("refresh-call", None);
    refresh.connect_activate({
        let submit = submit.clone();
        move |_, _| submit(Action::Refresh)
    });
    app.add_action(&refresh);
    reload.connect_clicked({
        let submit = submit.clone();
        move |_| submit(Action::Refresh)
    });
    start.connect_clicked({
        let submit = submit.clone();
        let current = current.clone();
        let number = number.clone();
        move |_| match current.borrow().clone() {
            Some(x) if x.incoming() => submit(Action::Answer(x)),
            None if tel::valid(&number.text()) => submit(Action::Dial(number.text().to_string())),
            _ => (),
        }
    });
    stop.connect_clicked({
        let current = current.clone();
        let submit = submit.clone();
        move |_| {
            if let Some(x) = current.borrow().clone() {
                submit(Action::End(x))
            }
        }
    });
    win.connect_close_request({
        let current = current.clone();
        let busy = busy.clone();
        let app = app.clone();
        let rx = rx.clone();
        move |_| {
            if busy.get() || current.borrow().is_some() {
                return glib::Propagation::Stop;
            }
            app.remove_action("refresh-call");
            rx.close();
            glib::Propagation::Proceed
        }
    });
    submit(Action::Refresh);
    win.present();
    let win = win.downgrade();
    spawn(async move {
        while let Ok(s) = rx.recv().await {
            if win.upgrade().is_none() {
                break;
            }
            if s.automatic && busy.get() {
                continue;
            }
            let incoming = s.call.as_ref().is_some_and(Call::incoming);
            let active = s.call.is_some();
            let old = current.replace(s.call.clone());
            if let Some(x) = &s.call {
                if x.direction == 2 || number.text().is_empty() {
                    number.set_text(x.number.as_deref().unwrap_or("未知号码"))
                }
            } else if old.is_some() {
                number.set_text("")
            }
            keys.set_visible(!active);
            number.set_editable(!active);
            info.set_text(&s.message);
            start.set_label(if incoming { "接听" } else { "拨打" });
            start.set_visible(!active || incoming);
            stop.set_visible(active);
            stop.set_label(if incoming { "拒接" } else { "挂断" });
            busy.set(false);
            ready.set(s.ready);
            panel.set_sensitive(true);
            update();
        }
    });
}
