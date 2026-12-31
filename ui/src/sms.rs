//! WMS indications are transfer-only on Clover. Save before acknowledging,
//! even when the Settings window is closed. No SMS content in notifications.
use super::*;
use serde::{Deserialize, Serialize};
use settings::{add_row, group, setting, Settings};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize, Clone)]
struct Message {
    peer: String,
    body: String,
    date: String,
    out: bool,
    part: Option<(u16, u8, u8)>,
}
fn folder() -> PathBuf {
    glib::user_data_dir().join("clover/messages")
}
fn runtime() -> PathBuf {
    glib::user_runtime_dir().join("clover-sms")
}
fn ensure(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)
}
fn save(dir: &Path, msg: &Message, id: &[u8]) -> io::Result<bool> {
    use ring::digest::{digest, SHA256};
    ensure(dir)?;
    let name: String = digest(&SHA256, id)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let file = dir.join(format!("{name}.json"));
    if file.exists() {
        return Ok(false);
    }
    let tmp = dir.join(format!(".{name}.{}", glib::uuid_string_random()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        f.write_all(&serde_json::to_vec(msg)?)?;
        f.sync_all()?;
        let new = match fs::hard_link(&tmp, &file) {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e),
        };
        fs::remove_file(&tmp)?;
        fs::File::open(dir)?.sync_all()?;
        Ok(new)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn incoming(data: &[u8]) -> io::Result<bool> {
    store_delivery(&folder(), data)
}
fn store_delivery(dir: &Path, data: &[u8]) -> io::Result<bool> {
    let Some(p) = pdu::decode(data) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    save(
        dir,
        &Message {
            peer: p.peer,
            body: p.body,
            date: p.date,
            out: false,
            part: p.part,
        },
        data,
    )
}
fn now() -> String {
    glib::DateTime::now_local()
        .and_then(|d| d.format("%Y-%m-%d %H:%M:%S"))
        .map(|v| v.to_string())
        .unwrap_or_default()
}
fn send(to: &str, body: &str) -> Result<(), &'static str> {
    let pdu = pdu::submit(to, body).ok_or("请检查号码和正文")?;
    let ims = wms::transport().map_err(|_| "未注册短信服务，未发送。请检查移动数据后刷新")?;
    let mut client = wms::Client::open().map_err(|_| "短信服务不可用，未发送")?;
    client
        .submit(&pdu, ims)
        .map_err(|_| "未能确认发送结果，请先向收件人核实，避免重复计费")?;
    let msg = Message {
        peer: to.to_string(),
        body: body.to_string(),
        date: now(),
        out: true,
        part: None,
    };
    let token = format!("{:?}", std::time::SystemTime::now());
    save(&folder(), &msg, token.as_bytes())
        .map_err(|_| "基带已接受，未能保存本地记录，请勿重复发送")?;
    Ok(())
}
fn import() -> io::Result<usize> {
    let mut client = wms::Client::open()?;
    let mut n = 0;
    for k in [0, 1] {
        for index in client.list(k)? {
            let pdu = client.stored(k, index)?;
            if incoming(&pdu).unwrap_or(false) {
                n += 1
            }
        }
    }
    Ok(n)
}
pub fn listen() {
    let _ = std::thread::Builder::new()
        .name("sms-receiver".into())
        .spawn(|| {
            let mut wait = 2;
            loop {
                let conn = wms::Client::open().and_then(|mut c| {
                    c.register_receiver()?;
                    Ok(c)
                });
                if let Ok(mut client) = conn {
                    let _ = fs::write(runtime(), std::process::id().to_string());
                    wait = 2;
                    let _ = client.receive(
                        |pdu| match incoming(pdu) {
                            Ok(new) => {
                                if new {
                                    glib::MainContext::default().invoke(|| {
                                        launch(&["notify-send", "短信", "收到新消息，打开短信查看"])
                                    });
                                }
                                true
                            }
                            Err(_) => false,
                        },
                        |status| {
                            let _ = fs::write(
                                glib::user_runtime_dir().join("clover-sms-result"),
                                status,
                            );
                        },
                    );
                }
                let _ = fs::remove_file(runtime());
                std::thread::sleep(Duration::from_secs(wait));
                wait = (wait * 2).min(120);
            }
        });
}
struct Item {
    msg: Message,
    files: Vec<PathBuf>,
}
fn history(dir: &Path) -> io::Result<Vec<Item>> {
    ensure(dir)?;
    let mut rows = vec![];
    for e in fs::read_dir(dir)?.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json")
            || !e.file_type()?.is_file()
            || e.metadata()?.len() > 16384
        {
            continue;
        }
        if let Ok(m) = serde_json::from_slice::<Message>(&fs::read(&p)?) {
            rows.push((m, p))
        }
    }
    rows.sort_by(|a, b| a.0.date.cmp(&b.0.date));
    let mut items = vec![];
    let mut groups = std::collections::HashMap::new();
    for (mut msg, path) in rows {
        if let Some((id, n, k)) = msg.part {
            if n == 0 || k == 0 || k > n {
                continue;
            }
            let key = (
                msg.peer.clone(),
                msg.date.chars().take(10).collect::<String>(),
                id,
                n,
            );
            let parts = groups.entry(key).or_insert_with(|| vec![None; n as usize]);
            parts[k as usize - 1] = Some((msg.body.clone(), path));
            if parts.iter().all(Option::is_some) {
                let (text, files): (Vec<_>, Vec<_>) =
                    parts.iter_mut().filter_map(Option::take).unzip();
                msg.body = text.concat();
                msg.part = None;
                items.push(Item { msg, files });
            }
        } else {
            items.push(Item {
                msg,
                files: vec![path],
            })
        }
    }
    for ((peer, date, _, n), parts) in groups {
        for (i, part) in parts.into_iter().enumerate() {
            if let Some((body, file)) = part {
                items.push(Item {
                    msg: Message {
                        peer: peer.clone(),
                        date: date.clone(),
                        body: format!("【分段 {}/{}】{body}", i + 1, n),
                        out: false,
                        part: None,
                    },
                    files: vec![file],
                })
            }
        }
    }
    items.sort_by(|a, b| b.msg.date.cmp(&a.msg.date));
    Ok(items)
}
fn compose(s: &Rc<Settings>, to: &str) {
    let d = settings::dialog(&s.win, "新建短信");
    d.set_default_width(460);
    let area = d.content_area();
    let number = gtk::Entry::builder()
        .placeholder_text("收件人号码")
        .input_purpose(gtk::InputPurpose::Phone)
        .text(to)
        .build();
    area.append(&number);
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .left_margin(10)
        .right_margin(10)
        .bottom_margin(10)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&text)
        .min_content_height(110)
        .build();
    area.append(&scroll);
    let counter = label("");
    counter.add_css_class("muted");
    area.append(&counter);
    let submit = d.add_button("发送", gtk::ResponseType::Ok);
    submit.add_css_class("primary");
    let buf = text.buffer();
    let update = {
        let buf = buf.downgrade();
        let n = number.downgrade();
        move || {
            let (Some(n), Some(buf)) = (n.upgrade(), buf.upgrade()) else {
                return;
            };
            let t = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            counter.set_text(&format!(
                "{} / 70  ·  单条短信，运营商可能收费",
                t.encode_utf16().count()
            ));
            submit.set_sensitive(pdu::submit(&n.text(), &t).is_some());
        }
    };
    update();
    let update = Rc::new(update);
    let u = update.clone();
    number.connect_changed(move |_| u());
    buf.connect_changed(move |_| update());
    let s = s.clone();
    spawn(async move {
        loop {
            if d.run_future().await != gtk::ResponseType::Ok {
                break;
            }
            let Some(to) = pdu::number(&number.text()) else {
                continue;
            };
            let message = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            if pdu::submit(&to, &message).is_none() {
                continue;
            }
            let confirm = gtk::Dialog::builder()
                .modal(true)
                .transient_for(&d)
                .destroy_with_parent(true)
                .title("确认发送")
                .build();
            let detail = label(&format!("向 {to} 发送 1 条短信？\n运营商可能收费。"));
            pad(&detail, 18);
            confirm.content_area().append(&detail);
            confirm.add_button("返回", gtk::ResponseType::Cancel);
            confirm
                .add_button("确认发送", gtk::ResponseType::Ok)
                .add_css_class("primary");
            let ok = confirm.run_future().await == gtk::ResponseType::Ok;
            confirm.close();
            if !ok {
                continue;
            }
            d.close();
            s.lock(true);
            s.message("正在提交短信，请勿重复操作…");
            let res = gio::spawn_blocking(move || send(&to, &message)).await;
            s.lock(false);
            s.message(match res {
                Ok(Ok(())) => "基带已接受短信，尚未确认送达",
                Ok(Err(e)) => e,
                _ => "发送结果未知，请勿重复发送",
            });
            return;
        }
        d.close();
    });
}
fn refresh(s: &Rc<Settings>, list: &gtk::Box) {
    let epoch = s.epoch.get();
    let owner = Rc::downgrade(s);
    let list = list.clone();
    spawn(async move {
        let rows = gio::spawn_blocking(|| history(&folder())).await;
        let Some(s) = owner.upgrade().filter(|s| s.epoch.get() == epoch) else {
            return;
        };
        clear(&list);
        let Ok(Ok(rows)) = rows else {
            s.message("无法读取短信记录");
            return;
        };
        if rows.is_empty() {
            list.append(&setting(
                "mail-unread-symbolic",
                "暂无短信",
                "收到的短信会显示在这里。",
            ));
            return;
        }
        for item in rows.into_iter().take(100) {
            let card = group();
            let box1 = v(6);
            pad(&box1, 14);
            let top = h(8);
            let msg = item.msg;
            let peer = stretch(&format!(
                "{}  {}",
                if msg.out { "已提交" } else { "收到" },
                msg.peer
            ));
            peer.add_css_class("section");
            top.append(&peer);
            let ts = label(&msg.date);
            ts.add_css_class("muted");
            top.append(&ts);
            box1.append(&top);
            let body = label(&msg.body);
            body.set_wrap(true);
            body.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            body.set_selectable(true);
            body.set_max_width_chars(38);
            box1.append(&body);
            let actions = h(8);
            actions.set_halign(gtk::Align::End);
            let weak = owner.clone();
            let local = item.files;
            let del = button("删除", move || {
                if let Some(s) = weak.upgrade() {
                    let paths = local.clone();
                    spawn(async move {
                        if settings::confirm(
                            &s.win,
                            "删除本地记录",
                            "只删除本机副本，SIM 卡中的短信会保留。",
                        )
                        .await
                            && paths
                                .iter()
                                .filter_map(|p| fs::remove_file(p).err())
                                .count()
                                > 0
                        {
                            s.message("部分记录未能删除")
                        }
                    })
                }
            });
            actions.append(&del);
            if pdu::number(&msg.peer).is_some() {
                let weak = owner.clone();
                let reply = button(if msg.out { "再写一条" } else { "回复" }, move || {
                    if let Some(s) = weak.upgrade() {
                        compose(&s, &msg.peer)
                    }
                });
                reply.add_css_class("light");
                actions.append(&reply);
            }
            box1.append(&actions);
            card.append(&box1);
            list.append(&card);
        }
    });
}
// Do not cache subscriber numbers or include qmicli output in diagnostics.
fn query(option: &str) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/timeout")
        .args(["5", "/usr/bin/qmicli", "-d", "qrtr://0", option])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}
fn field<'a>(data: &'a str, key: &str) -> Option<&'a str> {
    data.lines()
        .find_map(|l| l.trim_start().strip_prefix(key))
        .map(|v| v.trim().trim_matches('\''))
}
fn sim_number() -> Option<String> {
    if let Some(n) = query("--dms-get-msisdn")
        .and_then(|out| pdu::number(field(&out, "MSISDN:")?))
        .filter(|n| n.len() >= 5)
    {
        return Some(n);
    }
    for df in ["0x7FFF", "0x7F10"] {
        let Some(attr) = query(&format!("--uim-get-file-attributes=0x3F00,{df},0x6F40")) else {
            continue;
        };
        let size = field(&attr, "Record size:")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let count = field(&attr, "Record count:")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        if !(14..=255).contains(&size) {
            continue;
        }
        for i in 1..=count.min(2) {
            let Some(out) = query(&format!(
                "--uim-read-record=record-number={i},record-length={size},file=0x3F00-{df}-0x6F40"
            )) else {
                continue;
            };
            let Some((_, raw)) = out.split_once("Read result:") else {
                continue;
            };
            if let Ok(record) = raw
                .split(|c: char| c == ':' || c.is_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| u8::from_str_radix(s, 16))
                .collect::<Result<Vec<_>, _>>()
            {
                if record.len() == size {
                    if let Some(n) = pdu::msisdn(&record) {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}
#[test]
#[ignore = "requires a provisioned SIM on the tablet"]
fn sim_probe() {
    assert!(sim_number().is_some())
}

pub fn number_row(group: &gtk::Box) {
    let row = setting("phone-symbolic", "本机号码", "SIM 卡记录，以运营商为准");
    let show = gtk::Button::with_label("查看");
    show.set_valign(gtk::Align::Center);
    let value = label("");
    row.append(&value);
    row.append(&show);
    let serial = Rc::new(Cell::new(0u64));
    let hide = value.clone();
    show.connect_clicked(move |b| {
        let seq = serial.get() + 1;
        serial.set(seq);
        if !value.text().is_empty() {
            value.set_text("");
            b.set_label("查看");
            return;
        }
        b.set_sensitive(false);
        b.set_label("读取中");
        let (btn, val, gen) = (b.downgrade(), value.downgrade(), serial.clone());
        spawn(async move {
            let res = gio::spawn_blocking(sim_number).await;
            let (Some(b), Some(v)) = (btn.upgrade(), val.upgrade()) else {
                return;
            };
            b.set_sensitive(true);
            b.set_label("查看");
            if !b.is_mapped() || gen.get() != seq {
                return;
            }
            let number = res.ok().flatten();
            v.set_text(number.as_deref().unwrap_or("请在运营商 App 查询"));
            b.set_label("隐藏");
            later(60000, move || {
                if gen.get() == seq {
                    if let (Some(b), Some(v)) = (btn.upgrade(), val.upgrade()) {
                        v.set_text("");
                        b.set_label("查看");
                    }
                }
            })
        });
    });
    show.connect_unmap(move |b| {
        hide.set_text("");
        b.set_label("查看");
    });
    add_row(group, &row)
}

pub fn mode_row(s: &Rc<Settings>, group: &gtk::Box, page: &'static str) {
    let sms = Path::new("/sys/class/net/cloverims").exists();
    if Path::new("/sys/class/net/clover4g").exists() {
        if page == "mobile" {
            let row = setting(
                "phone-symbolic",
                "短信",
                if sms {
                    "随移动数据连接，使用独立的 IMS 通道"
                } else {
                    "IMS 接口不可用，移动数据仍可使用"
                },
            );
            let owner = Rc::downgrade(s);
            row.append(&button("查看短信", move || {
                if let Some(s) = owner.upgrade() {
                    s.open("sms")
                }
            }));
            add_row(group, &row);
        }
        return;
    }
    let row = setting(
        "phone-symbolic",
        "短信专用模式",
        if sms {
            "保持短信注册，上网请用 Wi-Fi"
        } else {
            "只使用短信时开启。开启移动数据也可收发短信"
        },
    );
    let owner = Rc::downgrade(s);
    let toggle = button(if sms { "关闭" } else { "开启" }, move || {
        let Some(s) = owner.upgrade() else { return };
        if s.busy.get() {
            return;
        }
        s.lock(true);
        spawn(async move {
            let confirmed = settings::confirm(
                &s.win,
                if sms {
                    "关闭短信专用模式？"
                } else {
                    "开启短信专用模式？"
                },
                if sms {
                    "将断开 IMS。之后可重新开启移动数据。"
                } else {
                    "仅在非漫游网络上连接。普通上网需要 Wi-Fi。收发短信可能计费。"
                },
            )
            .await;
            if !confirmed {
                s.lock(false);
                return;
            }
            s.message("正在切换短信专用模式…");
            let result = gio::spawn_blocking(move || {
                std::process::Command::new("/usr/bin/pkexec")
                    .args([
                        "--disable-internal-agent",
                        "/usr/local/sbin/clover-lte",
                        if sms { "sms-off" } else { "on" },
                    ])
                    .args((!sms).then_some("--sms-only"))
                    .status()
                    .is_ok_and(|v| v.success())
            })
            .await;
            s.lock(false);
            s.open(page);
            if !matches!(result, Ok(true)) {
                s.message("未能切换，请检查当前连接和管理员验证")
            }
        })
    });
    toggle.set_valign(gtk::Align::Center);
    row.append(&toggle);
    add_row(group, &row);
}
pub fn page(s: &Rc<Settings>, body: &gtk::Box) {
    let head = settings::heading("短信");
    let weak = Rc::downgrade(s);
    let new = button("新建短信", move || {
        if let Some(s) = weak.upgrade() {
            compose(&s, "")
        }
    });
    new.add_css_class("primary");
    head.append(&new);
    body.append(&head);
    let top = group();
    let ready = read(runtime())
        .parse::<u32>()
        .is_ok_and(|id| Path::new(&format!("/proc/{id}")).exists());
    let row = h(12);
    row.add_css_class("panel");
    row.append(&icons::Art::Sms.widget(24));
    let lines = v(2);
    let state = stretch("正在检查短信服务…");
    let detail = label("仅在本机保存，通知不显示内容。");
    detail.add_css_class("muted");
    detail.set_wrap(true);
    lines.append(&state);
    lines.append(&detail);
    row.append(&lines);
    let state = state.downgrade();
    spawn(async move {
        for i in 0..8 {
            let transport = gio::spawn_blocking(wms::transport).await;
            let Some(state) = state.upgrade() else { return };
            let pending = Path::new("/sys/class/net/cloverims").exists()
                && !matches!(transport, Ok(Ok(_)))
                && i < 7;
            state.set_text(match transport {
                _ if !ready => "收件监听尚未就绪，请稍后刷新",
                Ok(Ok(true)) => "短信服务已注册 · IMS",
                Ok(Ok(false)) => "短信服务已注册 · 3GPP",
                _ if pending => "正在注册 IMS 短信…",
                _ if !Path::new("/sys/class/net/clover4g").exists()
                    && !Path::new("/sys/class/net/cloverims").exists() =>
                {
                    "请开启移动数据或短信专用模式"
                }
                _ => "尚未注册短信服务",
            });
            if !pending {
                return;
            }
            drop(state);
            glib::timeout_future(Duration::from_secs(3)).await;
        }
    });
    let weak = Rc::downgrade(s);
    let sync = button("导入", move || {
        if let Some(s) = weak.upgrade() {
            spawn(async move {
                if !settings::confirm(
                    &s.win,
                    "导入短信",
                    "读取 SIM 卡与基带中已有的收件，保存到本机。不会删除原件。",
                )
                .await
                {
                    return;
                }
                s.lock(true);
                let result = gio::spawn_blocking(import).await;
                s.lock(false);
                match result {
                    Ok(Ok(n)) => s.message(&format!("已导入 {n} 条新记录")),
                    _ => s.message("无法完整读取，请稍后重试"),
                }
            });
        }
    });
    row.append(&sync);
    add_row(&top, &row);
    number_row(&top);
    mode_row(s, &top, "sms");
    body.append(&top);
    let head = settings::section("最近 100 条");
    let weak = Rc::downgrade(s);
    head.append(&button("刷新", move || {
        if let Some(s) = weak.upgrade() {
            s.open("sms")
        }
    }));
    body.append(&head);
    let list = v(8);
    body.append(&list);
    if ensure(&folder()).is_ok() {
        if let Ok(m) = gio::File::for_path(folder())
            .monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        {
            let weak = Rc::downgrade(s);
            let rows = list.downgrade();
            let pending = Rc::new(Cell::new(false));
            m.connect_changed(move |_, _, _, _| {
                if pending.replace(true) {
                    return;
                }
                let (p, w, r) = (pending.clone(), weak.clone(), rows.clone());
                later(200, move || {
                    p.set(false);
                    if let (Some(s), Some(list)) = (w.upgrade(), r.upgrade()) {
                        refresh(&s, &list)
                    }
                });
            });
            list.connect_unrealize(move |_| {
                m.cancel();
            });
        }
    }
    refresh(s, &list);
}
#[test]
fn private_history() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("clover-test-{}", glib::uuid_string_random()));
    let mut msg = Message {
        peer: "123".into(),
        date: "2026-12-01".into(),
        body: "好".into(),
        out: false,
        part: Some((1, 2, 2)),
    };
    assert!(save(&dir, &msg, b"2").unwrap());
    assert!(!save(&dir, &msg, b"2").unwrap());
    msg.part = Some((1, 2, 1));
    msg.body = "你".into();
    save(&dir, &msg, b"1").unwrap();
    let items = history(&dir).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].msg.body, "你好");
    for f in &items[0].files {
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600)
    }
    fs::remove_dir_all(dir).unwrap()
}

#[test]
fn received_text_survives_reopening_and_retransmission() {
    let dir = std::env::temp_dir().join(format!("clover-sms-{}", glib::uuid_string_random()));
    // Synthetic SMS-DELIVER, international sender, UCS-2, no network or real inbox.
    let data = [
        0, 0, 3, 145, 0x21, 0xf3, 0, 8, 0x62, 0x21, 0x13, 0x21, 0x41, 0, 0, 10, 0x6d, 0x4b, 0x8b,
        0xd5, 0, 48, 0, 55, 0, 49,
    ];
    assert!(store_delivery(&dir, &data[..data.len() - 1]).is_err());
    assert!(store_delivery(&dir, &data).unwrap());
    assert!(!store_delivery(&dir, &data).unwrap());
    let entries = history(&dir).unwrap();
    assert_eq!(entries.len(), 1);
    let m = &entries[0].msg;
    assert_eq!(m.body, "测试071");
    assert!(!m.out);
    assert_eq!(m.peer, "+123");
    assert!(pdu::submit(&m.peer, "收到").is_some());
    fs::remove_dir_all(dir).unwrap();
}
