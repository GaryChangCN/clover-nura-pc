//! WMS indications are transfer-only on Clover. Save before acknowledging,
//! even when the Messages window is closed. No SMS content in notifications.
pub mod app;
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
                                if new && notifications_enabled() {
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
            row.append(&button("管理", move || {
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
                    "重启后自动恢复短信专用模式，仅限非漫游网络。普通上网需要 Wi-Fi。收发短信可能计费。"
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
fn notifications_enabled() -> bool {
    read(config("sms-notifications")) != "off"
}

pub fn preferences(s: &Rc<Settings>, body: &gtk::Box) {
    let head = settings::heading("短信与通话");
    let open = settings::primary("打开短信");
    open.connect_clicked(|_| launch_ui(&["sms"]));
    head.append(&open);
    body.append(&head);
    let sim = group();
    number_row(&sim);
    mode_row(s, &sim, "sms");
    body.append(&sim);

    let head = settings::section("短信");
    let weak = Rc::downgrade(s);
    head.append(&button("刷新", move || {
        if let Some(s) = weak.upgrade() {
            s.open("sms")
        }
    }));
    body.append(&head);
    let top = group();
    let ready = read(runtime())
        .parse::<u32>()
        .is_ok_and(|id| Path::new(&format!("/proc/{id}")).exists());
    let row = h(12);
    row.add_css_class("panel");
    row.append(&icons::Art::Sms.widget(24));
    let state = stretch("正在检查短信服务…");
    row.append(&state);
    add_row(&top, &row);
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

    let row = setting(
        "preferences-system-notifications-symbolic",
        "新短信通知",
        "通知隐藏号码和正文。关闭后仍可收件。",
    );
    let notify = gtk::Switch::new();
    notify.set_valign(gtk::Align::Center);
    notify.set_active(notifications_enabled());
    let owner = Rc::downgrade(s);
    notify.connect_state_set(move |_, enabled| {
        let file = config("sms-notifications");
        let value = if enabled { "on" } else { "off" };
        if ensure(file.parent().unwrap()).is_ok()
            && glib::file_set_contents(&file, value.as_bytes()).is_ok()
        {
            glib::Propagation::Proceed
        } else {
            if let Some(s) = owner.upgrade() {
                s.message("无法保存通知偏好");
            }
            glib::Propagation::Stop
        }
    });
    row.append(&notify);
    add_row(&top, &row);

    let row = setting(
        "folder-download-symbolic",
        "导入已有短信",
        "读取 SIM 卡和基带中的收件，保留原件。",
    );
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
    body.append(&top);

    body.append(&settings::section("通话"));
    let calls = group();
    let row = setting(
        "phone-symbolic",
        "IMS 语音服务",
        #[cfg(feature = "experimental-voice")]
        call_audio::unavailable_reason().unwrap_or("VoLTE 试验功能，使用内置扬声器和麦克风。"),
        #[cfg(not(feature = "experimental-voice"))]
        "当前版本暂不支持接听或拨打电话。",
    );
    let status = label("检查中…");
    row.append(&status);
    #[cfg(feature = "experimental-voice")]
    row.append(&button("打开电话", || launch_ui(&["phone"])));
    add_row(&calls, &row);
    body.append(&calls);
    let status = status.downgrade();
    spawn(async move {
        let result = gio::spawn_blocking(wms::voice_registered).await;
        if let Some(status) = status.upgrade() {
            status.set_text(match result {
                Ok(Ok(true)) => "已注册",
                Ok(Ok(false)) => "未注册",
                _ => "状态不可用",
            });
        }
    });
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
