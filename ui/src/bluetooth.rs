use super::*;
use glib::variant::ObjectPath;
use settings::{confirm, dialog, heading, primary, Settings};
use std::collections::HashMap;
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "/org/bluez/hci0";
const AD: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT: &str = "/org/clover/Agent";
type Props = HashMap<String, glib::Variant>;
type Objects = HashMap<ObjectPath, HashMap<String, Props>>;
// BlueZ binds both discovery and Agent1 to the unique D-Bus sender.
// Keep that sender alive between requests, including between snapshot ticks.
thread_local! {
    static SYSTEM: RefCell<Option<gio::DBusConnection>> = const {RefCell::new(None)};
}
async fn connection() -> Result<gio::DBusConnection, glib::Error> {
    if let Some(bus) = SYSTEM
        .with(|s| s.borrow().clone())
        .filter(|c| !c.is_closed())
    {
        return Ok(bus);
    }
    let bus = gio::bus_get_future(gio::BusType::System).await?;
    SYSTEM.with(|s| s.replace(Some(bus.clone())));
    Ok(bus)
}
async fn call(
    path: &str,
    iface: &str,
    method: &str,
    args: Option<glib::Variant>,
    timeout: i32,
) -> Result<glib::Variant, glib::Error> {
    let bus = connection().await?;
    bus.call_future(
        Some(BLUEZ),
        path,
        iface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        timeout,
    )
    .await
}
#[derive(Default)]
pub struct Blue {
    scanning: Cell<bool>,
    registered: Cell<bool>,
    exported: Cell<bool>,
    selected: RefCell<String>,
    owner: RefCell<String>,
    prompt: RefCell<Option<gtk::Dialog>>,
}
impl Blue {
    pub fn stop(&self) {
        if self.scanning.replace(false) {
            spawn(async {
                let _ = call(ADAPTER, AD, "StopDiscovery", None, 6000).await;
            })
        }
    }
}
fn reject(reply: gio::DBusMethodInvocation) {
    reply.return_dbus_error("org.bluez.Error.Rejected", "Not approved")
}
fn agent(
    s: &Rc<Settings>,
    sender: Option<&str>,
    name: &str,
    args: glib::Variant,
    reply: gio::DBusMethodInvocation,
) {
    if sender != Some(s.bt.owner.borrow().as_str()) {
        return reject(reply);
    }
    if matches!(name, "Release" | "Cancel") {
        if name == "Release" {
            s.bt.registered.set(false)
        }
        if let Some(d) = s.bt.prompt.take() {
            d.response(gtk::ResponseType::Cancel)
        }
        return reply.return_value(None);
    }
    if s.bt.selected.borrow().is_empty()
        || args.child_value(0).str() != Some(s.bt.selected.borrow().as_str())
    {
        return reject(reply);
    }
    if matches!(name, "DisplayPinCode" | "DisplayPasskey") {
        let pin = if name == "DisplayPinCode" {
            args.child_get::<String>(1)
        } else {
            format!("{:06}", args.child_get::<u32>(1))
        };
        s.message(&format!("请在蓝牙键盘输入 {pin} 并按 Enter"));
        return reply.return_value(None);
    }
    let d = dialog(&s.win, "确认蓝牙配对");
    let entry = gtk::Entry::new();
    match name {
        "RequestPinCode" | "RequestPasskey" => {
            entry.set_max_length(if name == "RequestPasskey" { 6 } else { 16 });
            entry.set_placeholder_text(Some("设备配对码"));
            d.content_area().append(&entry);
            d.content_area().append(&button("键盘", || {
                launch(&["/usr/local/bin/clover-keyboard"])
            }));
        }
        "RequestConfirmation" => d.content_area().append(&label(&format!(
            "请核对两端配对码    {:06}",
            args.child_get::<u32>(1)
        ))),
        "AuthorizeService" => d.content_area().append(&label(&format!(
            "允许使用服务？\n{}",
            args.child_get::<String>(1)
        ))),
        "RequestAuthorization" => d.content_area().append(&label("允许此设备配对？")),
        _ => return reject(reply),
    }
    d.add_button("确认", gtk::ResponseType::Ok);
    s.bt.prompt.replace(Some(d.clone()));
    let method = name.to_owned();
    let s = s.clone();
    spawn(async move {
        let response = d.run_future().await;
        let code = entry.text();
        entry.set_text("");
        d.close();
        s.bt.prompt.take();
        if response != gtk::ResponseType::Ok || s.bt.selected.borrow().is_empty() {
            return reject(reply);
        }
        match method.as_str() {
            "RequestPinCode" if !code.is_empty() => {
                reply.return_value(Some(&(code.as_str(),).to_variant()))
            }
            "RequestPasskey" if code.bytes().all(|c| c.is_ascii_digit()) => {
                if let Ok(pin) = code.parse::<u32>() {
                    reply.return_value(Some(&(pin,).to_variant()))
                } else {
                    reject(reply)
                }
            }
            "RequestPinCode" | "RequestPasskey" => reject(reply),
            _ => reply.return_value(None),
        }
    });
}
async fn prepare(s: &Rc<Settings>) -> Result<(), glib::Error> {
    let bus = connection().await?;
    let owner = bus
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            Some(&(BLUEZ,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await?
        .child_get::<String>(0);
    if s.bt.owner.replace(owner.clone()) != owner {
        s.bt.registered.set(false)
    }
    if s.bt.registered.get() {
        return Ok(());
    }
    if !s.bt.exported.get() {
        let mut xml = String::from("<node><interface name='org.bluez.Agent1'>");
        for (method, input, output) in [
            ("Release", "", ""),
            ("Cancel", "", ""),
            ("RequestPinCode", "o", "s"),
            ("RequestPasskey", "o", "u"),
            ("DisplayPinCode", "os", ""),
            ("DisplayPasskey", "ouq", ""),
            ("RequestConfirmation", "ou", ""),
            ("RequestAuthorization", "o", ""),
            ("AuthorizeService", "os", ""),
        ] {
            xml += &format!("<method name='{method}'>");
            for (dir, types) in [("in", input), ("out", output)] {
                for t in types.chars() {
                    xml += &format!("<arg type='{t}' direction='{dir}'/>")
                }
            }
            xml += "</method>";
        }
        xml += "</interface></node>";
        let iface = gio::DBusNodeInfo::for_xml(&xml)?
            .lookup_interface("org.bluez.Agent1")
            .unwrap();
        let weak = Rc::downgrade(s);
        bus.register_object(AGENT, &iface)
            .method_call(move |_, sender, _, _, method, args, reply| {
                if let Some(s) = weak.upgrade() {
                    agent(&s, sender, method, args, reply)
                } else {
                    reject(reply)
                }
            })
            .build()?;
        s.bt.exported.set(true)
    }
    call(
        "/org/bluez",
        "org.bluez.AgentManager1",
        "RegisterAgent",
        Some((ObjectPath::try_from(AGENT).unwrap(), "KeyboardDisplay").to_variant()),
        5000,
    )
    .await?;
    s.bt.registered.set(true);
    Ok(())
}
#[derive(Clone)]
struct Device {
    path: ObjectPath,
    title: String,
    address: String,
    connected: bool,
    paired: bool,
    input: bool,
    named: bool,
    rssi: i16,
}
impl Device {
    fn new(path: ObjectPath, p: &Props) -> Self {
        let text = |k: &str| p.get(k).and_then(|v| v.str()).unwrap_or("").to_owned();
        let flag = |k: &str| p.get(k).and_then(|v| v.get::<bool>()).unwrap_or(false);
        let address = text("Address");
        let name = text("Name");
        let named = !name.is_empty();
        let title = if named {
            name
        } else if !text("Alias").is_empty() {
            text("Alias")
        } else {
            address.clone()
        };
        let input = text("Icon").starts_with("input-")
            || p.get("Class").and_then(|v| v.get::<u32>()).unwrap_or(0) & 0x1f00 == 0x500
            || p.get("UUIDs")
                .and_then(|v| v.get::<Vec<String>>())
                .unwrap_or_default()
                .iter()
                .any(|id| id.starts_with("00001812-") || id.starts_with("00001124-"));
        Self {
            path,
            title,
            named,
            input,
            address,
            connected: flag("Connected"),
            paired: flag("Paired"),
            rssi: p.get("RSSI").and_then(|v| v.get::<i16>()).unwrap_or(-127),
        }
    }
    async fn execute(&self, s: &Rc<Settings>, method: &str) -> Result<(), glib::Error> {
        if method == "RemoveDevice" {
            call(ADAPTER, AD, method, Some((&self.path,).to_variant()), 12000).await?;
        } else if method == "Pair" {
            prepare(s).await?;
            s.bt.selected.replace(self.path.to_string());
            let result = call(&self.path, DEVICE, "Pair", None, 90000).await;
            s.bt.selected.take();
            if let Some(d) = s.bt.prompt.take() {
                d.response(gtk::ResponseType::Cancel)
            }
            result?;
            call(&self.path, DEVICE, "Connect", None, 30000).await?;
        } else {
            call(&self.path, DEVICE, method, None, 30000).await?;
        }
        Ok(())
    }
}
struct View {
    owner: std::rc::Weak<Settings>,
    epoch: u64,
    scan: gtk::Button,
    power: gtk::Switch,
    syncing: Cell<bool>,
    starting: Cell<bool>,
    all: gtk::CheckButton,
    query: gtk::SearchEntry,
    count: gtk::Label,
    rows: gtk::Box,
    devices: RefCell<Vec<Device>>,
    generation: Cell<u64>,
    reading: Cell<bool>,
}
impl View {
    fn owner(&self) -> Option<Rc<Settings>> {
        self.owner.upgrade().filter(|s| s.epoch.get() == self.epoch)
    }
    fn refresh(self: &Rc<Self>) {
        if self.reading.replace(true) {
            return;
        }
        let view = self.clone();
        spawn(async move {
            let result = call(
                "/",
                "org.freedesktop.DBus.ObjectManager",
                "GetManagedObjects",
                None,
                8000,
            )
            .await;
            view.reading.set(false);
            let Some(s) = view.owner() else { return };
            if s.busy.get() {
                return;
            }
            let Ok(reply) = result else {
                s.message("蓝牙服务未就绪，请稍后重试");
                return;
            };
            let mut devices = Vec::new();
            let mut power = None;
            for (path, interfaces) in reply.child_get::<Objects>(0) {
                if path.as_str() == ADAPTER {
                    power = interfaces
                        .get(AD)
                        .and_then(|p| p.get("Powered"))
                        .and_then(|v| v.get::<bool>())
                } else if path.starts_with("/org/bluez/hci0/dev_") {
                    if let Some(props) = interfaces.get(DEVICE) {
                        devices.push(Device::new(path, props))
                    }
                }
            }
            devices.sort_by_key(|d| {
                (
                    !d.connected,
                    !d.paired,
                    !d.input,
                    !d.named,
                    std::cmp::Reverse(d.rssi),
                    d.title.clone(),
                )
            });
            let ready = power == Some(true);
            view.syncing.set(true);
            view.power.set_active(ready);
            view.power.set_state(ready);
            view.syncing.set(false);
            view.power
                .set_sensitive(power.is_some() && !view.starting.get());
            view.scan.set_sensitive(ready && !view.starting.get());
            view.query.set_sensitive(ready);
            view.all.set_sensitive(ready);
            if ready {
                view.devices.replace(devices);
                view.render();
            } else {
                view.stop(&s);
                view.devices.borrow_mut().clear();
                clear(&view.rows);
                view.count.set_text(if power.is_some() {
                    "蓝牙已关闭"
                } else {
                    "蓝牙控制器尚未就绪"
                });
            }
        })
    }
    fn set_power(self: &Rc<Self>, enabled: bool) {
        let Some(s) = self.owner() else { return };
        if s.busy.get() || self.starting.get() {
            return;
        }
        s.lock(true);
        let view = self.clone();
        spawn(async move {
            let proceed =
                enabled || confirm(&s.win, "关闭蓝牙？", "已连接的蓝牙键鼠和耳机会断开。").await;
            if proceed {
                s.message(if enabled {
                    "正在开启蓝牙…"
                } else {
                    "正在关闭蓝牙…"
                });
                if s.bt.scanning.replace(false) {
                    view.stop(&s);
                    let _ = call(ADAPTER, AD, "StopDiscovery", None, 6000).await;
                }
                let iface = "org.freedesktop.DBus.Properties";
                let result = call(
                    ADAPTER,
                    iface,
                    "Set",
                    Some((AD, "Powered", enabled.to_variant()).to_variant()),
                    12000,
                )
                .await;
                let actual = call(
                    ADAPTER,
                    iface,
                    "Get",
                    Some((AD, "Powered").to_variant()),
                    3000,
                )
                .await
                .ok()
                .and_then(|r| r.child_get::<glib::Variant>(0).get::<bool>());
                s.message(if result.is_ok() && actual == Some(enabled) {
                    ""
                } else {
                    "蓝牙切换未确认，请检查状态，避免连续重试。"
                });
            }
            s.lock(false);
            view.refresh();
        });
    }
    fn render(self: &Rc<Self>) {
        let Some(s) = self.owner() else { return };
        let q = self.query.text().trim().to_lowercase();
        let items = self.devices.borrow();
        let visible = items
            .iter()
            .filter(|d| {
                (d.input
                    || d.paired
                    || d.connected
                    || d.named
                    || self.all.is_active()
                    || !q.is_empty())
                    && format!("{} {}", d.title, d.address)
                        .to_lowercase()
                        .contains(&q)
            })
            .collect::<Vec<_>>();
        clear(&self.rows);
        self.count.set_label(&format!(
            "{}  {}",
            if s.bt.scanning.get() {
                "正在搜索"
            } else {
                "可用设备"
            },
            visible.len()
        ));
        if visible.is_empty() {
            self.rows
                .append(&label("让键鼠进入配对模式，再搜索附近设备。"))
        }
        for d in visible.into_iter().take(32) {
            let state = if d.connected {
                "已连接"
            } else if d.paired {
                "已配对"
            } else {
                "附近"
            };
            let sig = if d.rssi > -127 {
                format!("   {} dBm", d.rssi)
            } else {
                String::new()
            };
            let line = settings::row(&d.title, &format!("{state}   {}{sig}", d.address));
            line.prepend(&icon(
                if d.input {
                    "input-keyboard-symbolic"
                } else {
                    "bluetooth-active-symbolic"
                },
                21,
            ));
            if d.paired {
                line.append(&self.operation(d, "忘记", "RemoveDevice"))
            }
            let (name, method) = if d.connected {
                ("断开", "Disconnect")
            } else if d.paired {
                ("连接", "Connect")
            } else {
                ("配对", "Pair")
            };
            let b = self.operation(d, name, method);
            b.add_css_class("light");
            line.append(&b);
            self.rows.append(&line)
        }
    }
    fn operation(
        self: &Rc<Self>,
        device: &Device,
        title: &'static str,
        method: &'static str,
    ) -> gtk::Button {
        let weak = Rc::downgrade(self);
        let d = device.clone();
        button(title, move || {
            let Some(view) = weak.upgrade() else { return };
            let d = d.clone();
            spawn(async move {
                let Some(s) = view.owner() else { return };
                view.stop(&s);
                if matches!(method, "Pair" | "RemoveDevice")
                    && !confirm(
                        &s.win,
                        &format!("确认{title}？"),
                        &format!("{}\n{}", d.title, d.address),
                    )
                    .await
                {
                    return;
                }
                if view.owner().is_none() {
                    return;
                }
                s.lock(true);
                s.message("正在处理…");
                let success = d.execute(&s, method).await.is_ok();
                s.lock(false);
                s.message(if success {
                    ""
                } else {
                    "操作失败，请检查设备是否仍在配对范围内。"
                });
                view.refresh()
            })
        })
    }
    fn stop(&self, s: &Rc<Settings>) {
        self.generation.set(self.generation.get() + 1);
        s.bt.stop();
        self.scan.set_label("搜索附近设备")
    }
    fn toggle(self: &Rc<Self>) {
        let Some(s) = self.owner() else { return };
        if s.bt.scanning.get() {
            self.stop(&s);
            self.refresh();
            return;
        }
        let view = self.clone();
        view.starting.set(true);
        view.power.set_sensitive(false);
        self.scan.set_sensitive(false);
        s.message("");
        spawn(async move {
            let success = call(ADAPTER, AD, "StartDiscovery", None, 6000)
                .await
                .is_ok();
            view.starting.set(false);
            view.power.set_sensitive(true);
            view.scan.set_sensitive(true);
            if view.owner().is_none() {
                if success && !s.bt.scanning.get() {
                    let _ = call(ADAPTER, AD, "StopDiscovery", None, 6000).await;
                }
                return;
            }
            if !success {
                s.message("暂时无法搜索，请等待蓝牙就绪后重试");
                return;
            }
            s.bt.scanning.set(true);
            view.scan.set_label("停止搜索");
            let generation = view.generation.get();
            for _ in 0..10 {
                if view.owner().is_none() || view.generation.get() != generation {
                    return;
                }
                view.refresh();
                glib::timeout_future(Duration::from_millis(1800)).await;
            }
            if view.owner().is_some() && generation == view.generation.get() {
                view.stop(&s);
                view.refresh()
            }
        });
    }
}
pub fn page(s: &Rc<Settings>, page: &gtk::Box) {
    let top = heading("蓝牙");
    let view = Rc::new(View {
        owner: Rc::downgrade(s),
        epoch: s.epoch.get(),
        scan: primary("搜索附近设备"),
        power: gtk::Switch::builder()
            .sensitive(false)
            .valign(gtk::Align::Center)
            .build(),
        syncing: Cell::new(false),
        starting: Cell::new(false),
        all: gtk::CheckButton::with_label("包含未命名"),
        query: gtk::SearchEntry::new(),
        count: label("正在读取…"),
        rows: v(5),
        devices: Default::default(),
        generation: Cell::new(0),
        reading: Cell::new(false),
    });
    view.scan.set_sensitive(false);
    top.append(&view.scan);
    top.append(&view.power);
    let weak = Rc::downgrade(&view);
    view.power.connect_state_set(move |_, enabled| {
        let Some(v) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if v.syncing.get() {
            return glib::Propagation::Proceed;
        }
        v.set_power(enabled);
        glib::Propagation::Stop
    });
    page.append(&top);
    let search = h(10);
    view.query.set_placeholder_text(Some("按名称或地址筛选"));
    view.query.set_hexpand(true);
    search.append(&view.query);
    search.append(&view.all);
    page.append(&search);
    view.count.add_css_class("muted");
    page.append(&view.count);
    page.append(&view.rows);
    let weak = Rc::downgrade(&view);
    view.scan.connect_clicked(move |_| {
        if let Some(v) = weak.upgrade() {
            v.toggle()
        }
    });
    let weak = Rc::downgrade(&view);
    view.query.connect_search_changed(move |_| {
        if let Some(v) = weak.upgrade() {
            v.render()
        }
    });
    let weak = Rc::downgrade(&view);
    view.all.connect_toggled(move |_| {
        if let Some(v) = weak.upgrade() {
            v.render()
        }
    });
    view.refresh();
    let holder = RefCell::new(Some(view));
    top.connect_destroy(move |_| {
        holder.take();
    });
}
