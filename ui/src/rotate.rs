//! SensorProxy has already applied the tablet's mounting matrix.
use gio::prelude::*;
use std::{
    cell::RefCell,
    fs,
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    rc::Rc,
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SENSOR: &str = "net.hadess.SensorProxy";
const ANGLES: [&str; 4] = ["normal", "90", "180", "270"];
fn config() -> PathBuf {
    glib::user_config_dir().join("clover/orientation")
}
fn mode() -> String {
    fs::read_to_string(config())
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|m| m == "auto" || ANGLES.contains(&m.as_str()))
        .unwrap_or_else(|| "90".into())
}
fn save(value: &str) -> Result<()> {
    fs::create_dir_all(config().parent().unwrap())?;
    glib::file_set_contents(config(), format!("{value}\n").as_bytes())?;
    Ok(())
}
fn orientation(v: &str) -> Option<&'static str> {
    match v {
        "normal" => Some("normal"),
        "left-up" => Some("90"),
        "bottom-up" => Some("180"),
        "right-up" => Some("270"),
        _ => None,
    }
}
fn command() -> Command {
    let mut c = Command::new("/usr/bin/timeout");
    c.args(["3", "/usr/bin/wlr-randr"]);
    c
}
fn current() -> Result<String> {
    let out = command().arg("--json").output()?;
    let outputs: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    outputs
        .as_array()
        .and_then(|items| items.iter().find(|d| d["name"] == "DSI-1"))
        .and_then(|d| d["transform"].as_str())
        .filter(|t| ANGLES.contains(t))
        .map(str::to_owned)
        .ok_or("DSI-1 unavailable".into())
}
fn apply(angle: &str, start: bool) -> Result<()> {
    let mut c = command();
    c.args(["--output", "DSI-1", "--transform", angle]);
    if start {
        c.args(["--scale", "1.5"]);
    }
    if !c.status()?.success() {
        return Err("Display update failed".into());
    }
    Ok(())
}
fn watch() -> Result<()> {
    let proxy = gio::DBusProxy::for_bus_sync(
        gio::BusType::System,
        gio::DBusProxyFlags::NONE,
        None,
        SENSOR,
        "/net/hadess/SensorProxy",
        SENSOR,
        gio::Cancellable::NONE,
    )?;
    if !proxy
        .cached_property("HasAccelerometer")
        .is_some_and(|x| x.get::<bool>() == Some(true))
    {
        return Err("Accelerometer not ready".into());
    }
    let events = glib::MainLoop::new(None, false);
    let pending = Rc::new(RefCell::new(None::<glib::SourceId>));
    let weak = proxy.downgrade();
    let stop = events.clone();
    let schedule = Rc::new(move || {
        if let Some(old) = pending.take() {
            old.remove()
        }
        let (clear, stop, weak) = (pending.clone(), stop.clone(), weak.clone());
        pending.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(550),
            move || {
                clear.take();
                let Some(sensor) = weak.upgrade() else { return };
                if mode() != "auto" || sensor.name_owner().is_none() {
                    stop.quit();
                    return;
                }
                let Some(v) = sensor.cached_property("AccelerometerOrientation") else {
                    return;
                };
                if let Some(angle) = v.str().and_then(orientation) {
                    match current() {
                        Ok(now) if angle == now => (),
                        Ok(_) if mode() == "auto" && apply(angle, false).is_ok() => (),
                        _ => stop.quit(),
                    }
                }
            },
        )));
    });
    let change = schedule.clone();
    proxy.connect_local("g-properties-changed", false, move |_| {
        change();
        None
    });
    let change = schedule.clone();
    proxy.connect_notify_local(Some("g-name-owner"), move |_, _| change());
    let watcher = gio::File::for_path(config())
        .monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)?;
    let stop = events.clone();
    watcher.connect_changed(move |_, _, _, _| {
        if mode() != "auto" {
            stop.quit()
        }
    });
    let request = |method: &str| {
        proxy.call_sync(
            method,
            None,
            gio::DBusCallFlags::NONE,
            3000,
            gio::Cancellable::NONE,
        )
    };
    request("ClaimAccelerometer")?;
    if mode() == "auto" {
        schedule();
        events.run()
    }
    let _ = request("ReleaseAccelerometer");
    if mode() == "auto" {
        return Err("SensorProxy unavailable".into());
    }
    Ok(())
}
fn main() -> Result<()> {
    let mut action = std::env::args().nth(1).unwrap_or_else(|| "cycle".into());
    if action == "--verify" {
        return Ok(());
    }
    if action == "current" {
        println!("{}", current()?);
        return Ok(());
    }
    if action == "watch" {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(glib::user_runtime_dir().join("clover-orientation.lock"))?;
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Ok(());
        }
        if mode() == "auto" && watch().is_err() && mode() == "auto" {
            save(&current()?)?;
            let _ = Command::new("/usr/bin/notify-send")
                .args(["自动旋转不可用", "已锁定当前方向，请检查传感器服务。"])
                .status();
        }
        return Ok(());
    }
    let startup = action == "start";
    let previous = mode();
    if startup {
        action = previous.clone()
    }
    if action == "toggle" {
        action = if previous == "auto" {
            "lock".into()
        } else {
            "auto".into()
        }
    }
    if action == "cycle" || action == "lock" {
        let now = current()?;
        action = if action == "lock" {
            now
        } else {
            ANGLES[(ANGLES.iter().position(|a| a == &now).unwrap() + 1) % 4].into()
        };
    }
    if action == "auto" {
        if startup {
            apply("90", true)?
        }
        save("auto")?;
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg("watch")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        if let Err(e) = cmd.spawn() {
            save(&previous)?;
            return Err(e.into());
        }
    } else if ANGLES.contains(&action.as_str()) {
        save(&action)?;
        if let Err(e) = apply(&action, startup) {
            save(&previous)?;
            return Err(e);
        }
    } else {
        return Err("Unknown rotation".into());
    }
    Ok(())
}
#[test]
fn sensor_matrix() {
    for (input, angle) in ["normal", "left-up", "bottom-up", "right-up"]
        .into_iter()
        .zip(ANGLES)
    {
        assert_eq!(orientation(input), Some(angle))
    }
    assert_eq!(orientation("undefined"), None);
}
