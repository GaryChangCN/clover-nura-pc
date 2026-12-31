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
fn sample() -> String {
    let base = Path::new("/sys/firmware/devicetree/base/soc@0");
    let controller = base.join("usb@a800000/dr_mode");
    let mode = if controller.exists() {
        value(controller)
    } else {
        value(base.join("usb@a8f8800/usb@a800000/dr_mode"))
    };
    let bus = bus(Path::new("/sys/bus/usb/devices"));
    let battery = Path::new("/sys/class/power_supply/qcom-battery");
    let charger = Path::new("/sys/class/power_supply/pm660-charger");
    format!(
        concat!(
            "DWC3={} gadget={} USB_role={} Type-C_data={} Type-C_power={} ",
            "root_hubs={} external_hubs={} non_hub_devices={} HID_interfaces={} ",
            "storage_interfaces={} network_interfaces={} charger_online={} ",
            "battery={} capacity_pct={} raw_current_uA={} battery_uV={} input_uA={} input_uV={}"
        ),
        mode,
        attr("udc", "state"),
        attr("usb_role", "role"),
        attr("typec", "data_role"),
        attr("typec", "power_role"),
        bus.roots,
        bus.hubs,
        bus.devices,
        bus.hid,
        bus.storage,
        bus.net,
        value(charger.join("online")),
        value(battery.join("status")),
        value(battery.join("capacity")),
        value(battery.join("current_now")),
        value(battery.join("voltage_now")),
        value(charger.join("current_now")),
        value(charger.join("voltage_now"))
    )
}

fn main() {
    use std::time::{Duration, Instant};
    let args: Vec<_> = std::env::args().skip(1).collect();
    let seconds = match args.as_slice() {
        [] => 0,
        [flag, n] if flag == "--watch" => n.parse::<u64>().unwrap_or(u64::MAX),
        _ => u64::MAX,
    };
    if seconds > 900 {
        eprintln!("Usage: usb-check [--watch SECONDS] (max 900)");
        std::process::exit(2);
    }
    if seconds == 0 {
        println!("{}", sample());
        return;
    }
    // Bounded capture while the only USB port is disconnected from SSH.
    // Include transitions and a current sample every five seconds.
    let start = Instant::now();
    let mut previous = String::new();
    let mut next = Duration::ZERO;
    loop {
        let snapshot = sample();
        let status = snapshot.split(" raw_current_uA=").next().unwrap();
        let elapsed = start.elapsed();
        let done = elapsed >= Duration::from_secs(seconds);
        if previous != status || elapsed >= next || done {
            println!("t_ms={} {}", elapsed.as_millis(), snapshot);
            previous = status.into();
            next = elapsed + Duration::from_secs(5);
        }
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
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
