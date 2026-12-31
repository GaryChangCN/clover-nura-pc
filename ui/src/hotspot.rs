//! Shared IPv4 over a protected, user-scoped NetworkManager AP profile.
use super::*;
use glib::variant::ObjectPath;
use network::call;
use settings::{add_row, group, setting, Settings};
use std::collections::HashMap;
const ROOT: &str = "/org/freedesktop/NetworkManager";
const NM: &str = "org.freedesktop.NetworkManager";
const STORE: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const UUID: &str = "55dd89c0-bbb4-47de-a645-6474c981428c";
const WIFI: &str = "802-11-wireless";
const SEC: &str = "802-11-wireless-security";
type Props = HashMap<String, HashMap<String, glib::Variant>>;
type Res<T> = Result<T, &'static str>;
const FAILED: &str = "无法读取网络状态，请稍后重试";
fn obj(s: &str) -> ObjectPath {
    ObjectPath::try_from(s).unwrap()
}
struct Ap {
    name: String,
    password: String,
    five: bool,
}
impl Ap {
    fn fresh() -> Res<Self> {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0u8; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| "无法生成安全密码")?;
        let password = bytes
            .iter()
            .map(|b| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[usize::from(*b & 31)] as char)
            .collect();
        Ok(Self {
            name: "Clover LTE".into(),
            password,
            five: false,
        })
    }
    fn validate(&self) -> Res<()> {
        if self.name.trim().is_empty()
            || self.name.len() > 32
            || self.name.chars().any(char::is_control)
        {
            return Err("热点名称请用 1–32 字节，最多 10 个汉字");
        }
        if !(8..=63).contains(&self.password.len())
            || !self.password.bytes().all(|b| (32..=126).contains(&b))
        {
            return Err("密码请用 8–63 位英文、数字或半角符号");
        }
        Ok(())
    }
    fn profile(&self) -> glib::Variant {
        let perm = format!("user:{}:", glib::user_name().to_string_lossy());
        let profile = HashMap::from([
            (
                "connection",
                HashMap::from([
                    ("type", WIFI.to_variant()),
                    ("uuid", UUID.to_variant()),
                    ("id", "Clover Hotspot".to_variant()),
                    ("interface-name", "wlan0".to_variant()),
                    ("autoconnect", false.to_variant()),
                    ("permissions", vec![perm].to_variant()),
                ]),
            ),
            (
                WIFI,
                HashMap::from([
                    ("ssid", self.name.as_bytes().to_vec().to_variant()),
                    ("mode", "ap".to_variant()),
                    (
                        "channel",
                        (if self.five { 36u32 } else { 6u32 }).to_variant(),
                    ),
                    ("band", if self.five { "a" } else { "bg" }.to_variant()),
                ]),
            ),
            (
                SEC,
                HashMap::from([
                    ("key-mgmt", "wpa-psk".to_variant()),
                    ("proto", vec!["rsn"].to_variant()),
                    ("pairwise", vec!["ccmp"].to_variant()),
                    ("group", vec!["ccmp"].to_variant()),
                    ("psk", self.password.to_variant()),
                ]),
            ),
            ("ipv4", HashMap::from([("method", "shared".to_variant())])),
            ("ipv6", HashMap::from([("method", "disabled".to_variant())])),
        ]);
        (profile,).to_variant()
    }
    fn qr(&self) -> String {
        let esc = |s: &str| {
            s.chars().fold(String::new(), |mut v, c| {
                if "\\;,:\"".contains(c) {
                    v.push('\\')
                }
                v.push(c);
                v
            })
        };
        format!(
            "WIFI:T:WPA;S:{};P:{};;",
            esc(&self.name),
            esc(&self.password)
        )
    }
}
async fn prop(path: &str, iface: &str, name: &str) -> Res<glib::Variant> {
    call(
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        Some((iface, name).to_variant()),
    )
    .await
    .map(|v| v.child_get(0))
    .map_err(|_| FAILED)
}
async fn device() -> Res<String> {
    call(
        ROOT,
        NM,
        "GetDeviceByIpIface",
        Some(("wlan0",).to_variant()),
    )
    .await
    .map(|v| v.child_value(0).str().unwrap().to_owned())
    .map_err(|_| "请先打开 Wi-Fi")
}
async fn active() -> Res<Option<String>> {
    let path = prop(
        &device().await?,
        "org.freedesktop.NetworkManager.Device",
        "ActiveConnection",
    )
    .await?;
    let p = path.str().ok_or(FAILED)?;
    if p == "/" || prop(p, ACTIVE, "Uuid").await?.str() != Some(UUID) {
        return Ok(None);
    }
    Ok(Some(p.into()))
}
async fn saved() -> Res<Option<String>> {
    let found = call(
        STORE,
        SETTINGS,
        "GetConnectionByUuid",
        Some((UUID,).to_variant()),
    )
    .await;
    match found {
        Ok(v) => Ok(Some(v.child_value(0).str().ok_or(FAILED)?.into())),
        Err(e)
            if gio::DBusError::remote_error(&e).is_some_and(|s| {
                s.ends_with(".InvalidConnection") || s.ends_with(".UnknownConnection")
            }) =>
        {
            Ok(None)
        }
        Err(_) => Err("无法读取热点配置"),
    }
}
async fn load(path: &str) -> Res<Ap> {
    let p = call(path, PROFILE, "GetSettings", None)
        .await
        .map_err(|_| FAILED)?
        .child_get::<Props>(0);
    let wifi = p.get(WIFI).ok_or(FAILED)?;
    if wifi.get("mode").and_then(|v| v.str()) != Some("ap") {
        return Err("热点配置冲突，未更改已有连接");
    }
    let name = String::from_utf8(wifi.get("ssid").and_then(|v| v.get()).ok_or(FAILED)?)
        .map_err(|_| FAILED)?;
    let five = wifi.get("band").and_then(|v| v.str()) == Some("a");
    let secret = call(path, PROFILE, "GetSecrets", Some((SEC,).to_variant()))
        .await
        .map_err(|_| "无法读取热点密码")?
        .child_get::<Props>(0);
    let password = secret
        .get(SEC)
        .and_then(|s| s.get("psk"))
        .and_then(|v| v.get())
        .ok_or("密码不可用")?;
    Ok(Ap {
        name,
        password,
        five,
    })
}
async fn start(ap: Ap) -> Res<()> {
    ap.validate()?;
    if route() != "4G" {
        return Err("请先连接移动数据，并断开当前 Wi-Fi 网络");
    }
    let dev = device().await?;
    if prop(ROOT, NM, "WirelessEnabled").await?.get() != Some(true) {
        return Err("请先打开 Wi-Fi");
    }
    if prop(
        &dev,
        "org.freedesktop.NetworkManager.Device",
        "ActiveConnection",
    )
    .await?
    .str()
        != Some("/")
    {
        return Err("Wi-Fi 正在使用，请先断开连接");
    }
    let denied = "无法保存热点，请检查网络管理权限";
    let path = if let Some(p) = saved().await? {
        load(&p).await?;
        call(&p, PROFILE, "Update", Some(ap.profile()))
            .await
            .map_err(|_| denied)?;
        p
    } else {
        call(STORE, SETTINGS, "AddConnection", Some(ap.profile()))
            .await
            .map_err(|_| denied)?
            .child_value(0)
            .str()
            .ok_or(FAILED)?
            .to_owned()
    };
    let failed = "热点启动失败，请尝试 2.4 GHz 或检查 Wi-Fi 状态";
    let path = call(
        ROOT,
        NM,
        "ActivateConnection",
        Some((obj(&path), obj(&dev), obj("/")).to_variant()),
    )
    .await
    .map_err(|_| failed)?
    .child_value(0);
    let path = path.str().ok_or(FAILED)?;
    for _ in 0..32 {
        glib::timeout_future(Duration::from_millis(750)).await;
        match prop(path, ACTIVE, "State")
            .await
            .ok()
            .and_then(|v| v.get::<u32>())
        {
            Some(2) => {
                launch_ui(&["hotspot-watch"]);
                return Ok(());
            }
            Some(1) => (),
            _ => return Err(failed),
        }
    }
    let _ = stop(path).await;
    Err(failed)
}
async fn stop(path: &str) -> Res<()> {
    if active().await?.as_deref() != Some(path) {
        return Err("连接已变化，请刷新");
    }
    call(
        ROOT,
        NM,
        "DeactivateConnection",
        Some((obj(path),).to_variant()),
    )
    .await
    .map_err(|_| "关闭失败，请重试")?;
    for _ in 0..25 {
        glib::timeout_future(Duration::from_millis(200)).await;
        if active().await?.as_deref() != Some(path) {
            return Ok(());
        }
    }
    Err("热点正在关闭，请稍后刷新")
}
async fn stations() -> Option<Vec<String>> {
    gio::spawn_blocking(|| {
        let id = read("/sys/class/net/wlan0/ifindex").parse().ok()?;
        let rows = neli_wifi::Socket::connect()
            .ok()?
            .get_station_info(id)
            .ok()?;
        Some(
            rows.into_iter()
                .map(|s| match s.bssid.as_deref() {
                    Some([_, _, _, a, b, c]) => format!("设备 · {a:02X}:{b:02X}:{c:02X}"),
                    _ => "已连接设备".to_owned(),
                })
                .collect(),
        )
    })
    .await
    .ok()
    .flatten()
}
thread_local! {static WATCH:Cell<u64>=const{Cell::new(0)};static ON:Cell<bool>=const{Cell::new(false)};}
pub fn running() -> bool {
    ON.with(Cell::get)
}
pub fn watch() {
    let token = WATCH.with(|v| {
        v.set(v.get() + 1);
        v.get()
    });
    spawn(async move {
        let mut idle = None;
        let mut watched = String::new();
        loop {
            let state = active().await;
            if WATCH.with(Cell::get) != token {
                return;
            }
            let path = match state {
                Ok(Some(path)) => path,
                Err(_) if running() => {
                    idle = None;
                    glib::timeout_future(Duration::from_secs(30)).await;
                    continue;
                }
                _ => {
                    ON.with(|v| v.set(false));
                    return;
                }
            };
            if watched != path {
                idle = None;
                watched = path.clone()
            }
            ON.with(|v| v.set(true));
            if read(config("hotspot-idle")) != "off"
                && stations().await.is_some_and(|s| s.is_empty())
            {
                let since = idle.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() >= Duration::from_secs(600)
                    && WATCH.with(Cell::get) == token
                    && read(config("hotspot-idle")) != "off"
                    && stop(&path).await.is_ok()
                {
                    ON.with(|v| v.set(false));
                    launch(&["notify-send", "移动热点", "10 分钟没有设备连接，热点已关闭"]);
                    return;
                }
            } else {
                idle = None
            }
            glib::timeout_future(Duration::from_secs(30)).await;
        }
    });
}
fn show_qr(s: &Settings, ap: &Ap) {
    let Ok(code) = qrcode::QrCode::new(ap.qr()) else {
        s.message("无法生成二维码");
        return;
    };
    let d = settings::dialog(&s.win, "扫码连接热点");
    let canvas = gtk::DrawingArea::new();
    let size = code.width() as i32;
    let scale = (300 / (size + 8)).max(3);
    canvas.set_content_width((size + 8) * scale);
    canvas.set_content_height((size + 8) * scale);
    canvas.set_draw_func(move |_, cr, w, h| {
        cr.set_source_rgb(1., 1., 1.);
        let _ = cr.paint();
        cr.set_source_rgb(0., 0., 0.);
        for y in 0..size {
            for x in 0..size {
                if code[(x as usize, y as usize)] == qrcode::Color::Dark {
                    cr.rectangle(
                        ((w - size * scale) / 2 + x * scale) as f64,
                        ((h - size * scale) / 2 + y * scale) as f64,
                        scale as f64,
                        scale as f64,
                    );
                }
            }
        }
        let _ = cr.fill();
    });
    d.content_area().append(&canvas);
    d.content_area()
        .append(&label("二维码含热点密码，请勿公开分享。"));
    d.connect_response(|d, _| d.close());
    d.present();
}
pub fn page(s: &Rc<Settings>, body: &gtk::Box) {
    let head = settings::heading("移动热点");
    let weak = Rc::downgrade(s);
    let refresh = button("刷新", move || {
        if let Some(s) = weak.upgrade() {
            s.open("hotspot")
        }
    });
    head.append(&refresh);
    body.append(&head);
    let epoch = s.epoch.get();
    let weak = Rc::downgrade(s);
    let body = body.clone();
    spawn(async move {
        let state = active().await;
        let ap = match saved().await {
            Ok(Some(path)) => load(&path).await,
            Ok(None) => Ap::fresh(),
            Err(e) => Err(e),
        };
        let Some(s) = weak.upgrade().filter(|s| s.epoch.get() == epoch) else {
            return;
        };
        let path = match state {
            Ok(v) => v,
            Err(e) => {
                s.message(e);
                return;
            }
        };
        let on = path.is_some();
        let group1 = group();
        let line = setting(
            "network-wireless-hotspot-symbolic",
            if on {
                "热点已开启"
            } else {
                "共享移动数据"
            },
            if on && route() != "4G" {
                "未连接 4G，请检查上网来源"
            } else {
                "使用 4G 流量，通过 Wi-Fi 分享网络"
            },
        );
        let toggle = settings::primary(if on { "关闭热点" } else { "开启热点" });
        toggle.set_valign(gtk::Align::Center);
        line.append(&toggle);
        add_row(&group1, &line);
        body.append(&group1);
        let card = group();
        let name = gtk::Entry::new();
        name.set_width_chars(14);
        name.set_max_length(32);
        name.set_hexpand(true);
        let password = gtk::PasswordEntry::new();
        password.set_show_peek_icon(true);
        password.set_hexpand(true);
        let band = gtk::DropDown::from_strings(&["2.4 GHz", "5 GHz"]);
        let edit = setting("network-wireless-symbolic", "名称", "");
        edit.append(&name);
        add_row(&card, &edit);
        let pw = setting("changes-prevent-symbolic", "密码", "");
        pw.append(&password);
        add_row(&card, &pw);
        let freq = setting(
            "network-transmit-receive-symbolic",
            "频段",
            "推荐 2.4 GHz，部分设备无法加入 5 GHz",
        );
        freq.append(&band);
        add_row(&card, &freq);
        body.append(&settings::section("热点属性"));
        body.append(&card);
        name.set_editable(!on);
        password.set_editable(!on);
        band.set_sensitive(!on);
        match ap {
            Ok(ap) => {
                name.set_text(&ap.name);
                password.set_text(&ap.password);
                band.set_selected(ap.five as u32);
                if on {
                    let weak = Rc::downgrade(&s);
                    let qr = button("二维码", move || {
                        if let Some(s) = weak.upgrade() {
                            show_qr(&s, &ap)
                        }
                    });
                    edit.append(&qr);
                }
            }
            Err(e) => {
                toggle.set_sensitive(on);
                card.set_sensitive(false);
                s.message(e)
            }
        }
        let idle = setting(
            "preferences-system-time-symbolic",
            "自动关闭",
            "连续 10 分钟无设备连接时关闭热点",
        );
        let switch = gtk::Switch::new();
        switch.set_valign(gtk::Align::Center);
        switch.set_active(read(config("hotspot-idle")) != "off");
        switch.connect_state_set(|_, v| {
            if std::fs::write(config("hotspot-idle"), if v { "on" } else { "off" }).is_err() {
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        idle.append(&switch);
        add_row(&card, &idle);
        let owner = Rc::downgrade(&s);
        toggle.connect_clicked(move |_| {
            let Some(s) = owner.upgrade() else { return };
            if s.busy.get() {
                return;
            }
            let ap = Ap {
                name: name.text().to_string(),
                password: password.text().to_string(),
                five: band.selected() == 1,
            };
            let path = path.clone();
            s.lock(true);
            s.message(if on {
                "正在关闭热点…"
            } else {
                "正在创建热点…"
            });
            spawn(async move {
                let res = if let Some(p) = path {
                    let r = stop(&p).await;
                    if r.is_ok() {
                        glib::timeout_future(Duration::from_millis(650)).await;
                        launch_ui(&["hotspot-watch"]);
                    }
                    r
                } else {
                    start(ap).await
                };
                s.lock(false);
                match res {
                    Ok(()) => s.open("hotspot"),
                    Err(e) => s.message(e),
                }
            });
        });
        if on {
            let clients = group();
            body.append(&settings::section("已连接的设备"));
            body.append(&clients);
            loop {
                let list = stations().await;
                if weak.upgrade().is_none_or(|s| s.epoch.get() != epoch) {
                    break;
                }
                clear(&clients);
                match list {
                    Some(v) if v.is_empty() => {
                        add_row(&clients, &settings::row("暂无设备连接", ""))
                    }
                    Some(v) => {
                        for text in v {
                            add_row(&clients, &setting("phone-symbolic", &text, ""))
                        }
                    }
                    None => add_row(&clients, &settings::row("无法读取设备列表", "")),
                }
                glib::timeout_future(Duration::from_secs(6)).await;
                if s.epoch.get() != epoch {
                    break;
                }
                if !matches!(active().await, Ok(Some(_))) {
                    if s.epoch.get() == epoch && !s.busy.get() {
                        s.open("hotspot")
                    }
                    break;
                }
            }
        }
    });
}
#[test]
fn protected_shared_profile() {
    let mut ap = Ap::fresh().unwrap();
    ap.validate().unwrap();
    let profile = ap.profile().child_get::<Props>(0);
    assert_eq!(profile[WIFI]["channel"].get(), Some(6u32));
    assert_eq!(profile["ipv4"]["method"].str(), Some("shared"));
    assert_eq!(profile[SEC]["key-mgmt"].str(), Some("wpa-psk"));
    assert_eq!(profile["connection"]["autoconnect"].get(), Some(false));
    ap.name = "测;试".into();
    ap.password = "1234:5678".into();
    assert_eq!(ap.qr(), r"WIFI:T:WPA;S:测\;试;P:1234\:5678;;");
    ap.name = "中".repeat(11);
    assert!(ap.validate().is_err());
    ap.name = "clover".into();
    ap.password = "1234567".into();
    assert!(ap.validate().is_err());
}
