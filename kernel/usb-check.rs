//! One-shot, read-only Clover USB diagnostics. No USB identifiers or descriptor strings.
use std::{
    fs,
    path::{Path, PathBuf},
};

fn value(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path)
        .map(|v| {
            v.trim_matches(|c: char| c.is_whitespace() || c == '\0')
                .to_string()
        })
        .unwrap_or_else(|_| "unknown".into())
}
fn entries(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
#[derive(Default)]
struct Bus {
    roots: usize,
    hubs: usize,
    devices: usize,
    hid: usize,
    storage: usize,
    net: usize,
}
fn bus(path: &Path) -> Bus {
    let mut out = Bus::default();
    for d in entries(path) {
        let Some(name) = d.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(id) = name.strip_prefix("usb") {
            if id.parse::<u32>().is_ok() && value(d.join("bDeviceClass")) == "09" {
                out.roots += 1
            }
        } else if name.contains(':') {
            match value(d.join("bInterfaceClass")).as_str() {
                "03" => out.hid += 1,
                "08" => out.storage += 1,
                _ => {}
            }
            out.net += entries(&d.join("net")).count();
        } else if name.contains('-') {
            match value(d.join("bDeviceClass")).as_str() {
                "09" => out.hubs += 1,
                "unknown" => {}
                _ => out.devices += 1,
            }
        }
    }
    out
}
fn attr(class: &str, key: &str) -> String {
    let vals: Vec<_> = entries(&Path::new("/sys/class").join(class))
        .filter(|p| {
            class != "typec"
                || p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .strip_prefix("port")
                    .is_some_and(|id| id.parse::<usize>().is_ok())
        })
        .map(|p| value(p.join(key)))
        .collect();
    if vals.is_empty() {
        "unavailable".into()
    } else {
        vals.join(",")
    }
}
fn main() {
    let mode = value("/sys/firmware/devicetree/base/soc@0/usb@a8f8800/usb@a800000/dr_mode");
    let bus = bus(Path::new("/sys/bus/usb/devices"));
    let battery = Path::new("/sys/class/power_supply/qcom-battery");
    println!(
        "DWC3={} gadget={} USB_role={} Type-C_data={} Type-C_power={}",
        mode,
        attr("udc", "state"),
        attr("usb_role", "role"),
        attr("typec", "data_role"),
        attr("typec", "power_role")
    );
    println!("root_hubs={} external_hubs={} non_hub_devices={} HID_interfaces={} storage_interfaces={} network_interfaces={}",
        bus.roots,bus.hubs,bus.devices,bus.hid,bus.storage,bus.net);
    println!(
        "charger_online={} battery={} capacity_pct={} raw_current_uA={}",
        value("/sys/class/power_supply/pm660-charger/online"),
        value(battery.join("status")),
        value(battery.join("capacity")),
        value(battery.join("current_now"))
    );
}
#[test]
fn enumerated_hubs_are_not_root_hubs() {
    let p = std::env::temp_dir().join(format!("clover-usb-test-{}", std::process::id()));
    fs::create_dir(&p).unwrap();
    for (name, val) in [
        ("usb1", "09"),
        ("1-2", "09"),
        ("1-2.1", "00"),
        ("1-2.1:1.0", "03"),
        ("1-2.2:1.0", "08"),
    ] {
        let d = p.join(name);
        fs::create_dir(&d).unwrap();
        fs::write(
            d.join(if name.contains(':') {
                "bInterfaceClass"
            } else {
                "bDeviceClass"
            }),
            val,
        )
        .unwrap();
    }
    fs::create_dir_all(p.join("1-2.3:1.0/net/eth0")).unwrap();
    let result = bus(&p);
    assert_eq!(
        (
            result.roots,
            result.hubs,
            result.devices,
            result.hid,
            result.storage,
            result.net
        ),
        (1, 1, 1, 1, 1, 1)
    );
    fs::remove_dir_all(p).unwrap();
}
