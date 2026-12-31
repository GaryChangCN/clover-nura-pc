//! libnm handles profile compatibility. Only immutable snapshots leave its worker.
use super::*;
use glib::variant::ObjectPath;
use settings::{confirm, dialog, heading, primary, Settings};
use std::collections::HashMap;
const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
#[derive(Clone, Debug)]
struct Ap {
    title: String,
    ssid: Vec<u8>,
    auth: &'static str,
    path: String,
    profile: Option<String>,
    strength: u8,
    active: bool,
}
#[derive(Default)]
struct Snapshot {
    enabled: bool,
    hardware: bool,
    device: String,
    aps: Vec<Ap>,
    resume: Option<((i32, u64, u8), String, String)>,
    disconnected: bool,
    initializing: bool,
}
fn eligible(radio: bool, hw: bool, state: u32, automatic: bool, idle: bool) -> bool {
    radio && hw && state == 30 && automatic && idle
}
fn auth(rsn: u32, wpa: u32, flags: u32) -> &'static str {
    if rsn & 0x400 != 0 {
        "WPA3"
    } else if rsn & 0x100 != 0 {
        "WPA2"
    } else if wpa & 0x100 != 0 {
        "WPA"
    } else if rsn & 0x800 != 0 {
        "OWE"
    } else if rsn | wpa | (flags & 1) != 0 {
        "高级认证"
    } else {
        "开放网络"
    }
}
mod nm {
    use super::*;
    use glib::{
        ffi::{g_bytes_get_data, GBytes, GPtrArray},
        translate::from_glib_full,
    };
    use std::ffi::{c_char, c_void, CStr};
    type Ptr = *mut c_void;
    #[link(name = "nm")]
    extern "C" {
        fn nm_client_new(cancel: Ptr, error: Ptr) -> Ptr;
        fn nm_client_wireless_get_enabled(c: Ptr) -> i32;
        fn nm_client_wireless_hardware_get_enabled(c: Ptr) -> i32;
        fn nm_client_get_device_by_iface(c: Ptr, name: *const c_char) -> Ptr;
        fn nm_client_get_connections(c: Ptr) -> *const GPtrArray;
        fn nm_device_wifi_get_access_points(d: Ptr) -> *const GPtrArray;
        fn nm_device_wifi_get_active_access_point(d: Ptr) -> Ptr;
        fn nm_device_get_state(d: Ptr) -> u32;
        fn nm_device_get_autoconnect(d: Ptr) -> i32;
        fn nm_connection_get_setting_connection(c: Ptr) -> Ptr;
        fn nm_connection_get_setting_wireless(c: Ptr) -> Ptr;
        fn nm_setting_wireless_get_mode(s: Ptr) -> *const c_char;
        fn nm_setting_connection_get_autoconnect(s: Ptr) -> i32;
        fn nm_setting_connection_get_autoconnect_priority(s: Ptr) -> i32;
        fn nm_setting_connection_get_timestamp(s: Ptr) -> u64;
        fn nm_device_connection_valid(d: Ptr, c: Ptr) -> i32;
        fn nm_access_point_connection_valid(ap: Ptr, c: Ptr) -> i32;
        fn nm_access_point_get_ssid(ap: Ptr) -> *mut GBytes;
        fn nm_access_point_get_strength(ap: Ptr) -> u8;
        fn nm_access_point_get_rsn_flags(ap: Ptr) -> u32;
        fn nm_access_point_get_wpa_flags(ap: Ptr) -> u32;
        fn nm_access_point_get_flags(ap: Ptr) -> u32;
        fn nm_object_get_path(o: Ptr) -> *const c_char;
    }
    unsafe fn path(o: Ptr) -> String {
        CStr::from_ptr(nm_object_get_path(o))
            .to_string_lossy()
            .into_owned()
    }
    unsafe fn list(arr: *const GPtrArray) -> Vec<Ptr> {
        if arr.is_null() || (*arr).len == 0 {
            return vec![];
        }
        std::slice::from_raw_parts((*arr).pdata, (*arr).len as usize).to_vec()
    }
    pub fn snapshot() -> Option<Snapshot> {
        // The client owns all NMObject pointers below. No main-context iteration,
        // cross-thread access or borrowed data is allowed past its lifetime.
        glib::MainContext::new()
            .with_thread_default(|| unsafe {
                let c = nm_client_new(std::ptr::null_mut(), std::ptr::null_mut());
                if c.is_null() {
                    return None;
                }
                let _owner: glib::Object = from_glib_full(c.cast::<glib::gobject_ffi::GObject>());
                let mut data = Snapshot {
                    enabled: nm_client_wireless_get_enabled(c) != 0,
                    hardware: nm_client_wireless_hardware_get_enabled(c) != 0,
                    ..Default::default()
                };
                let dev = nm_client_get_device_by_iface(c, c"wlan0".as_ptr());
                if dev.is_null() {
                    return Some(data);
                }
                data.device = path(dev);
                if !data.enabled {
                    return Some(data);
                }
                let active = nm_device_wifi_get_active_access_point(dev);
                data.initializing = nm_device_get_state(dev) == 20;
                data.disconnected = eligible(
                    data.enabled,
                    data.hardware,
                    nm_device_get_state(dev),
                    nm_device_get_autoconnect(dev) != 0,
                    active.is_null(),
                );
                let saved = list(nm_client_get_connections(c))
                    .into_iter()
                    .filter(|p| nm_device_connection_valid(dev, *p) != 0)
                    .collect::<Vec<_>>();
                for ap in list(nm_device_wifi_get_access_points(dev)) {
                    let bytes = nm_access_point_get_ssid(ap);
                    if bytes.is_null() {
                        continue;
                    }
                    let mut len = 0;
                    let raw = g_bytes_get_data(bytes, &mut len);
                    if raw.is_null() || len == 0 {
                        continue;
                    }
                    let ssid = std::slice::from_raw_parts(raw as *const u8, len).to_vec();
                    let title = String::from_utf8_lossy(&ssid).replace(char::is_control, "�");
                    if data.disconnected {
                        for &p in &saved {
                            let s = nm_connection_get_setting_connection(p);
                            let wifi = nm_connection_get_setting_wireless(p);
                            if s.is_null()
                                || wifi.is_null()
                                || nm_setting_connection_get_autoconnect(s) == 0
                                || nm_access_point_connection_valid(ap, p) == 0
                            {
                                continue;
                            }
                            let mode = nm_setting_wireless_get_mode(wifi);
                            if !mode.is_null() && CStr::from_ptr(mode) != c"infrastructure" {
                                continue;
                            }
                            let rank = (
                                nm_setting_connection_get_autoconnect_priority(s),
                                nm_setting_connection_get_timestamp(s),
                                nm_access_point_get_strength(ap),
                            );
                            if data.resume.as_ref().is_none_or(|old| old.0 < rank) {
                                data.resume = Some((rank, path(p), path(ap)));
                            }
                        }
                    }
                    let profile = saved
                        .iter()
                        .find(|p| nm_access_point_connection_valid(ap, **p) != 0)
                        .map(|p| path(*p));
                    data.aps.push(Ap {
                        title,
                        ssid,
                        profile,
                        auth: auth(
                            nm_access_point_get_rsn_flags(ap),
                            nm_access_point_get_wpa_flags(ap),
                            nm_access_point_get_flags(ap),
                        ),
                        path: path(ap),
                        strength: nm_access_point_get_strength(ap),
                        active: ap == active && nm_device_get_state(dev) == 100,
                    });
                }
                data.aps.sort_by_key(|ap| {
                    (
                        !ap.active,
                        ap.profile.is_none(),
                        std::cmp::Reverse(ap.strength),
                    )
                });
                let mut seen = std::collections::HashSet::new();
                data.aps.retain(|a| seen.insert((a.ssid.clone(), a.auth)));
                Some(data)
            })
            .ok()
            .flatten()
    }
}
// A user-restricted profile may only become eligible after desktop login.
// Give NM the first attempt. Never turn a radio on, or retry a failed password.
pub fn restore() {
    spawn(async {
        for delay in [5, 13] {
            glib::timeout_future_seconds(delay).await;
            let Some(s) = gio::spawn_blocking(nm::snapshot).await.ok().flatten() else {
                continue;
            };
            if !s.enabled || !s.hardware {
                return;
            }
            if s.device.is_empty() || s.initializing {
                continue;
            }
            if !s.disconnected {
                return;
            }
            if let Some((_, profile, ap)) = s.resume {
                let obj = |s: &str| ObjectPath::try_from(s).expect("NM path");
                let _ = call(
                    ROOT,
                    NM,
                    "ActivateConnection",
                    Some((obj(&profile), obj(&s.device), obj(&ap)).to_variant()),
                )
                .await;
                return;
            }
        }
    });
}
#[test]
fn login_restore_gate() {
    assert!(eligible(true, true, 30, true, true));
    for state in [0, 10, 20, 40, 60, 70, 100, 110, 120] {
        assert!(!eligible(true, true, state, true, true))
    }
    assert!(!eligible(false, true, 30, true, true));
    assert!(!eligible(true, false, 30, true, true));
    assert!(!eligible(true, true, 30, false, true));
    assert!(!eligible(true, true, 30, true, false));
}
type Props = HashMap<&'static str, glib::Variant>;
fn profile(ap: &Ap, pass: &str) -> HashMap<&'static str, Props> {
    let perm = format!("user:{}:", glib::user_name().to_string_lossy());
    let mut p = HashMap::from([
        (
            "connection",
            Props::from([
                ("id", ap.title.to_variant()),
                ("type", "802-11-wireless".to_variant()),
                ("permissions", vec![perm].to_variant()),
            ]),
        ),
        (
            "802-11-wireless",
            Props::from([("ssid", ap.ssid.to_variant())]),
        ),
    ]);
    if ap.auth != "开放网络" {
        let mgmt = match ap.auth {
            "OWE" => "owe",
            "WPA3" => "sae",
            _ => "wpa-psk",
        };
        let mut sec = Props::from([("key-mgmt", mgmt.to_variant())]);
        if !pass.is_empty() {
            sec.insert("psk", pass.to_variant());
        }
        p.insert("802-11-wireless-security", sec);
    }
    p
}
fn valid(auth: &str, p: &str) -> bool {
    if auth == "WPA3" {
        (1..=63).contains(&p.len())
    } else {
        (8..=63).contains(&p.len()) || p.len() == 64 && p.bytes().all(|x| x.is_ascii_hexdigit())
    }
}
pub(super) async fn call(
    path: &str,
    iface: &str,
    method: &str,
    args: Option<glib::Variant>,
) -> Result<glib::Variant, glib::Error> {
    let bus = gio::bus_get_future(gio::BusType::System).await?;
    bus.call_future(
        Some(NM),
        path,
        iface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        18000,
    )
    .await
}
async fn change(ap: &Ap, forget: bool, pass: &str) -> bool {
    let Some(snap) = gio::spawn_blocking(nm::snapshot).await.ok().flatten() else {
        return false;
    };
    if !snap.aps.iter().any(|a| {
        a.path == ap.path
            && a.ssid == ap.ssid
            && a.auth == ap.auth
            && a.profile == ap.profile
            && a.active == ap.active
    }) {
        return false;
    }
    let obj = |s: &str| ObjectPath::try_from(s).expect("NM object path");
    if forget {
        return call(
            ap.profile.as_deref().unwrap(),
            "org.freedesktop.NetworkManager.Settings.Connection",
            "Delete",
            None,
        )
        .await
        .is_ok();
    }
    if ap.active {
        return call(
            &snap.device,
            "org.freedesktop.NetworkManager.Device",
            "Disconnect",
            None,
        )
        .await
        .is_ok();
    }
    let device = obj(&snap.device);
    let point = obj(&ap.path);
    let result = if let Some(p) = &ap.profile {
        call(
            ROOT,
            NM,
            "ActivateConnection",
            Some((obj(p), device, point).to_variant()),
        )
        .await
    } else {
        call(
            ROOT,
            NM,
            "AddAndActivateConnection",
            Some((profile(ap, pass), device, point).to_variant()),
        )
        .await
    };
    let Ok(reply) = result else { return false };
    let active = reply.child_value(if ap.profile.is_some() { 0 } else { 1 });
    for _ in 0..30 {
        glib::timeout_future(Duration::from_secs(1)).await;
        let Ok(reply) = call(
            active.str().unwrap(),
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(("org.freedesktop.NetworkManager.Connection.Active", "State").to_variant()),
        )
        .await
        else {
            return false;
        };
        match reply.child_get::<glib::Variant>(0).get::<u32>() {
            Some(2) => return true,
            Some(1) => (),
            _ => return false,
        }
    }
    false
}

struct Wifi {
    owner: std::rc::Weak<Settings>,
    epoch: u64,
    rows: gtk::Box,
    radio: gtk::Switch,
    scan: gtk::Button,
    query: gtk::SearchEntry,
    count: gtk::Label,
    data: RefCell<Snapshot>,
    reading: Cell<bool>,
}
impl Wifi {
    fn owner(&self) -> Option<Rc<Settings>> {
        self.owner.upgrade().filter(|s| s.epoch.get() == self.epoch)
    }
    fn refresh(self: &Rc<Self>) {
        if self.reading.replace(true) {
            return;
        }
        self.scan.set_sensitive(false);
        self.radio.set_sensitive(false);
        let w = self.clone();
        spawn(async move {
            let Some(s) = w.owner() else { return };
            let result = gio::spawn_blocking(nm::snapshot).await.ok().flatten();
            if w.owner().is_none() {
                return;
            }
            if let Some(data) = result {
                w.radio.set_active(data.enabled);
                w.radio.set_state(data.enabled);
                w.radio.set_sensitive(data.hardware);
                w.scan
                    .set_sensitive(data.enabled && !data.device.is_empty());
                w.query.set_sensitive(data.enabled);
                w.data.replace(data);
                w.render();
            } else {
                s.message("无法读取网络，请刷新");
                w.scan.set_sensitive(true)
            }
            w.reading.set(false);
        })
    }
    fn render(self: &Rc<Self>) {
        let data = self.data.borrow();
        clear(&self.rows);
        let q = self.query.text().trim().to_lowercase();
        let aps = data
            .aps
            .iter()
            .filter(|a| a.title.to_lowercase().contains(&q))
            .collect::<Vec<_>>();
        let summary = if !data.enabled {
            "已关闭".into()
        } else if data.device.is_empty() {
            "网卡未就绪".into()
        } else if aps.is_empty() {
            "未找到网络".into()
        } else {
            format!("{} 个网络", aps.len())
        };
        self.count.set_text(&summary);
        for ap in aps.into_iter().take(32) {
            let b = gtk::Button::new();
            let bar = h(12);
            let level = ["weak", "ok", "good", "excellent"][(ap.strength as usize / 25).min(3)];
            bar.append(&icon(
                &format!("network-wireless-signal-{level}-symbolic"),
                21,
            ));
            bar.append(&stretch(&ap.title));
            let state = label(if ap.active {
                "已连接"
            } else if ap.profile.is_some() {
                "已保存"
            } else {
                ap.auth
            });
            state.add_css_class("muted");
            bar.append(&state);
            bar.append(&icon("go-next-symbolic", 16));
            b.set_child(Some(&bar));
            let weak = Rc::downgrade(self);
            let info = ap.clone();
            b.connect_clicked(move |_| {
                if let Some(w) = weak.upgrade() {
                    let ap = info.clone();
                    spawn(async move { w.detail(ap).await })
                }
            });
            self.rows.append(&b)
        }
        self.rows.set_visible(self.rows.first_child().is_some())
    }
    async fn detail(self: Rc<Self>, ap: Ap) {
        let Some(s) = self.owner() else { return };
        let d = dialog(&s.win, "Wi-Fi");
        let title = label(&ap.title);
        title.set_wrap(true);
        title.set_max_width_chars(28);
        title.add_css_class("heading");
        d.content_area().append(&title);
        d.content_area().append(&label(ap.auth));
        if ap.profile.is_some() {
            d.add_button("忘记", gtk::ResponseType::Other(1));
        }
        let advanced = ap.profile.is_none() && ap.auth == "高级认证";
        let ok = d.add_button(
            if ap.active {
                "断开"
            } else if advanced {
                "高级设置"
            } else {
                "连接"
            },
            gtk::ResponseType::Ok,
        );
        ok.add_css_class("primary");
        let input = gtk::PasswordEntry::new();
        input.set_show_peek_icon(true);
        if !ap.active && ap.profile.is_none() && matches!(ap.auth, "WPA" | "WPA2" | "WPA3") {
            input.set_hexpand(true);
            input.set_placeholder_text(Some(if ap.auth == "WPA3" {
                "密码"
            } else {
                "密码，至少 8 个字符"
            }));
            ok.set_sensitive(false);
            let auth = ap.auth;
            input.connect_changed(move |w| ok.set_sensitive(valid(auth, &w.text())));
            let line = h(6);
            line.append(&input);
            line.append(&button("键盘", || {
                launch(&["/usr/local/bin/clover-keyboard"])
            }));
            d.content_area().append(&line);
            input.set_activates_default(true);
            d.set_default_response(gtk::ResponseType::Ok);
            input.grab_focus();
        }
        let response = d.run_future().await;
        let pass = input.text();
        input.set_text("");
        d.close();
        let forget = response == gtk::ResponseType::Other(1) && ap.profile.is_some();
        if forget {
            if !confirm(&s.win, "忘记网络？", &ap.title).await {
                return;
            }
        } else if response != gtk::ResponseType::Ok {
            return;
        } else if advanced {
            return settings::utility("nm-connection-editor");
        }
        if self.owner().is_none() {
            return;
        }
        s.lock(true);
        s.message("正在处理…");
        let ok = change(&ap, forget, &pass).await;
        s.lock(false);
        s.message(if ok {
            ""
        } else {
            "操作失败，请检查信号、密码或已保存的配置。"
        });
        self.refresh()
    }
}
pub fn page(s: &Rc<Settings>, page: &gtk::Box) {
    let w = Rc::new(Wifi {
        owner: Rc::downgrade(s),
        epoch: s.epoch.get(),
        rows: v(0),
        radio: gtk::Switch::new(),
        scan: primary("刷新"),
        query: gtk::SearchEntry::new(),
        count: label("读取中…"),
        data: Default::default(),
        reading: Cell::new(false),
    });
    let bar = heading("Wi-Fi");
    w.count.add_css_class("muted");
    bar.append(&w.count);
    w.query.set_placeholder_text(Some("查找网络"));
    w.query.set_max_width_chars(10);
    w.query.set_width_chars(9);
    bar.append(&w.query);
    bar.append(&w.scan);
    w.radio.set_valign(gtk::Align::Center);
    bar.append(&w.radio);
    page.append(&bar);
    w.rows.add_css_class("panel");
    page.append(&w.rows);
    let advanced = tile("preferences-system-symbolic", "高级网络设置", || {
        settings::utility("nm-connection-editor")
    });
    advanced.add_css_class("panel");
    page.append(&advanced);
    let weak = Rc::downgrade(&w);
    w.query.connect_search_changed(move |_| {
        if let Some(w) = weak.upgrade() {
            w.render()
        }
    });
    let weak = Rc::downgrade(&w);
    w.scan.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            spawn(async move {
                let Some(s) = w.owner() else { return };
                let dev = w.data.borrow().device.clone();
                w.scan.set_sensitive(false);
                w.count.set_text("扫描中…");
                s.message("");
                if !dev.is_empty() {
                    let res = call(
                        &dev,
                        "org.freedesktop.NetworkManager.Device.Wireless",
                        "RequestScan",
                        Some((Props::new(),).to_variant()),
                    )
                    .await;
                    if res.is_ok() {
                        glib::timeout_future(Duration::from_millis(3200)).await
                    } else if w.owner().is_some() {
                        s.message("暂时无法扫描，已显示缓存结果")
                    }
                }
                w.refresh()
            })
        }
    });
    let weak = Rc::downgrade(&w);
    w.radio.connect_state_set(move |_, enabled| {
        let Some(w) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if w.reading.get() {
            return glib::Propagation::Proceed;
        }
        w.radio.set_sensitive(false);
        w.scan.set_sensitive(false);
        spawn(async move {
            let Some(s) = w.owner() else { return };
            if s.busy.get() {
                w.refresh();
                return;
            }
            s.lock(true);
            // A cached AP list may be stale if NetworkManager just roamed.
            if !enabled
                && !confirm(
                    &s.win,
                    "关闭 Wi-Fi？",
                    "Wi-Fi 将断开，已连接的移动数据可能产生流量。",
                )
                .await
            {
                s.lock(false);
                w.refresh();
                return;
            }
            s.message(if enabled {
                "正在开启 Wi-Fi…"
            } else {
                "正在关闭 Wi-Fi…"
            });
            if call(
                ROOT,
                "org.freedesktop.DBus.Properties",
                "Set",
                Some((NM, "WirelessEnabled", enabled.to_variant()).to_variant()),
            )
            .await
            .is_err()
            {
                if w.owner().is_some() {
                    s.message("无法切换 Wi-Fi，请检查无线开关")
                }
            } else if w.owner().is_some() {
                s.message("")
            }
            glib::timeout_future(Duration::from_millis(600)).await;
            s.lock(false);
            w.refresh()
        });
        glib::Propagation::Stop
    });
    w.refresh();
    // The page owns the controller, and callbacks on child widgets only hold weak references.
    let holder = RefCell::new(Some(w));
    bar.connect_destroy(move |_| {
        holder.take();
    });
}
#[test]
fn wifi_types() {
    assert_eq!(auth(0x500, 0, 1), "WPA3");
    assert_eq!(auth(0x100, 0, 1), "WPA2");
    assert!(valid("WPA2", "test1234"));
    assert!(!valid("WPA2", "12345"));
    assert!(valid("WPA3", "x"));
    let a = Ap {
        ssid: vec![1u8, 2],
        active: false,
        profile: None,
        title: "unit".into(),
        auth: "WPA2",
        path: "/ap".into(),
        strength: 90,
    };
    assert_eq!(
        profile(&a, "example1").to_variant().type_().as_str(),
        "a{sa{sv}}"
    );
}
