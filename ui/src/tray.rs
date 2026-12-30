use super::*;
const WATCH: &str = "org.kde.StatusNotifierWatcher";
const PATH: &str = "/StatusNotifierWatcher";
const XML: &str = r#"<node><interface name="org.kde.StatusNotifierWatcher">
 <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
 <method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
 <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
 <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
 <property name="ProtocolVersion" type="i" access="read"/>
 <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
 <signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
 <signal name="StatusNotifierHostRegistered"/>
</interface></node>"#;
pub fn register(bus: &gio::DBusConnection, update: impl Fn() + 'static) {
    let items = Rc::new(RefCell::new(std::collections::BTreeMap::new()));
    let list = items.clone();
    let info = gio::DBusNodeInfo::for_xml(XML)
        .unwrap()
        .lookup_interface(WATCH)
        .unwrap();
    bus.register_object(PATH, &info)
        .method_call(move |conn, sender, _, _, method, args, reply| {
            if method == "RegisterStatusNotifierItem" {
                let name = args.child_get::<String>(0);
                let (service, obj) = if name.starts_with('/') {
                    (sender.unwrap_or(""), name.as_str())
                } else {
                    (name.as_str(), "/StatusNotifierItem")
                };
                if !gio::dbus_is_name(service) || !glib::Variant::is_object_path(obj) {
                    reply.return_dbus_error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "Invalid item",
                    );
                    return;
                }
                let key = format!("{service}{obj}");
                if !items.borrow().contains_key(&key) {
                    let id = key.clone();
                    let all = items.clone();
                    let watch = gio::bus_watch_name_on_connection(
                        &conn,
                        service,
                        gio::BusNameWatcherFlags::NONE,
                        |_, _, _| {},
                        move |c, _| {
                            if let Some(w) = all.borrow_mut().remove(&id) {
                                gio::bus_unwatch_name(w);
                                let _ = c.emit_signal(
                                    None,
                                    PATH,
                                    WATCH,
                                    "StatusNotifierItemUnregistered",
                                    Some(&(&id,).to_variant()),
                                );
                            }
                        },
                    );
                    items.borrow_mut().insert(key.clone(), watch);
                    let _ = conn.emit_signal(
                        None,
                        PATH,
                        WATCH,
                        "StatusNotifierItemRegistered",
                        Some(&(key,).to_variant()),
                    );
                }
            }
            reply.return_value(None);
        })
        .property(move |_, _, _, _, name| match name {
            "RegisteredStatusNotifierItems" => list
                .borrow()
                .keys()
                .cloned()
                .collect::<Vec<String>>()
                .to_variant(),
            "IsStatusNotifierHostRegistered" => true.to_variant(),
            _ => 0i32.to_variant(),
        })
        .build()
        .expect("tray");
    gio::bus_own_name_on_connection(
        bus,
        WATCH,
        gio::BusNameOwnerFlags::NONE,
        |_, _| {},
        |_, _| {},
    );
    let cb = Rc::new(update);
    for (iface, member) in [
        ("org.kde.StatusNotifierItem", "NewIcon"),
        ("org.freedesktop.DBus", "NameOwnerChanged"),
    ] {
        let cb = cb.clone();
        bus.signal_subscribe(
            None,
            Some(iface),
            Some(member),
            None,
            if member == "NewIcon" {
                None
            } else {
                Some("org.fcitx.Fcitx5")
            },
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, _| cb(),
        );
    }
}
