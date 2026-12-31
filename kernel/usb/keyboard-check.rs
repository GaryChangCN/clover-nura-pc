//! Linux arm64 only. Exercise hid-generic and evdev with UHID or USB loopback.
//! Never open physical keyboards or send reports before grabbing our own device.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

const CREATE2: u32 = 11;
const INPUT2: u32 = 12;
const BUS_USB: u16 = 3;
const EVIOCGRAB: usize = 0x40044590;
const EVIOCGUNIQ64: usize = 0x80404508;
const NONBLOCK: i32 = 0x800;
const NOFOLLOW: i32 = 0x20000;
const WAIT: Duration = Duration::from_millis(10);

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

// Generic keyboard, 8 modifier bits, reserved byte and a six-key array.
const DESCRIPTOR: &[u8] = &[
    0x05, 1, 0x09, 6, 0xa1, 1, 0x05, 7, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 8,
    0x81, 2, 0x95, 1, 0x75, 8, 0x81, 1, 0x95, 6, 0x75, 8, 0x15, 0, 0x25, 0x65, 0x19, 0, 0x29, 0x65,
    0x81, 0, 0xc0,
];

fn send(fd: &mut File, data: &[u8]) -> io::Result<()> {
    if fd.write(data)? != data.len() {
        return Err(io::Error::other("short HID write"));
    }
    Ok(())
}

fn create(hid: &mut File, tag: &str) -> io::Result<()> {
    // Packed uhid_event + uhid_create2_req (include/uapi/linux/uhid.h).
    let mut data = vec![0; 280 + DESCRIPTOR.len()];
    data[..4].copy_from_slice(&CREATE2.to_ne_bytes());
    let name = b"Clover virtual keyboard check";
    data[4..4 + name.len()].copy_from_slice(name);
    data[196..196 + tag.len()].copy_from_slice(tag.as_bytes());
    data[260..262].copy_from_slice(&(DESCRIPTOR.len() as u16).to_ne_bytes());
    data[262..264].copy_from_slice(&BUS_USB.to_ne_bytes());
    data[280..].copy_from_slice(DESCRIPTOR);
    send(hid, &data)
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().into()
}

// Only use the kernel dummy UDC. Never bind this function to the tablet port.
const GADGET: &str = "/sys/kernel/config/usb_gadget/clover-keyboard-check";
const DUMMY: &str = "dummy_udc.0";
struct Loopback;
impl Drop for Loopback {
    fn drop(&mut self) {
        let dir = Path::new(GADGET);
        if text(dir.join("UDC")) == DUMMY {
            let _ = fs::write(dir.join("UDC"), "\n");
        }
        let _ = fs::remove_file(dir.join("configs/c.1/hid.test"));
        for path in ["configs/c.1", "functions/hid.test", "strings/0x409"] {
            let _ = fs::remove_dir(dir.join(path));
        }
        let _ = fs::remove_dir(dir);
    }
}
fn loopback(tag: &str) -> io::Result<(Loopback, File)> {
    let dir = Path::new(GADGET);
    if !Path::new("/sys/class/udc/dummy_udc.0")
        .canonicalize()?
        .starts_with("/sys/devices/platform/dummy_udc.0")
        || Path::new("/dev/hidg0").exists()
    {
        return Err(io::Error::other(
            "need an unused dummy_udc.0 and HID function",
        ));
    }
    fs::create_dir(dir)?;
    let guard = Loopback;
    for path in ["strings/0x409", "configs/c.1", "functions/hid.test"] {
        fs::create_dir(dir.join(path))?;
    }
    for (path, val) in [
        ("idVendor", "0x1d6b"),
        ("idProduct", "0x0104"),
        ("strings/0x409/serialnumber", tag),
        ("strings/0x409/product", "Clover test keyboard"),
        ("functions/hid.test/subclass", "1"),
        ("functions/hid.test/protocol", "1"),
        ("functions/hid.test/report_length", "8"),
    ] {
        fs::write(dir.join(path), val)?;
    }
    fs::write(dir.join("functions/hid.test/report_desc"), DESCRIPTOR)?;
    std::os::unix::fs::symlink(
        dir.join("functions/hid.test"),
        dir.join("configs/c.1/hid.test"),
    )?;
    fs::write(dir.join("UDC"), DUMMY)?;
    let end = Instant::now() + Duration::from_secs(2);
    while Instant::now() < end && !Path::new("/dev/hidg0").exists() {
        std::thread::sleep(WAIT);
    }
    let f = OpenOptions::new()
        .write(true)
        .custom_flags(NONBLOCK | NOFOLLOW)
        .open("/dev/hidg0")?;
    Ok((guard, f))
}

fn grab_own_keyboard(tag: &str, usb: bool) -> io::Result<File> {
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        for entry in fs::read_dir("/sys/class/input")?.flatten() {
            let event = entry.file_name();
            if !event.to_string_lossy().starts_with("event") {
                continue;
            }
            let Ok(node) = entry.path().canonicalize() else {
                continue;
            };
            let root = if usb {
                "/sys/devices/platform/dummy_hcd.0"
            } else {
                "/sys/devices/virtual/misc/uhid"
            };
            if !node.starts_with(root) || text(node.join("device/uniq")) != tag {
                continue;
            }
            let dev = text(node.join("dev"));
            let properties = text(format!("/run/udev/data/c{dev}"));
            if !properties.lines().any(|s| s == "E:ID_INPUT_KEYBOARD=1") {
                continue;
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(NONBLOCK | NOFOLLOW)
                .open(Path::new("/dev/input").join(event))?;
            let mut uniq = [0u8; 64];
            // Check the open fd too, in case the event number was recycled.
            if unsafe { ioctl(file.as_raw_fd(), EVIOCGUNIQ64, uniq.as_mut_ptr()) } < 0
                || uniq.split(|b| *b == 0).next() != Some(tag.as_bytes())
            {
                return Err(io::Error::other("virtual keyboard identity mismatch"));
            }
            if unsafe { ioctl(file.as_raw_fd(), EVIOCGRAB, 1i32) } != 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(file);
        }
        std::thread::sleep(WAIT);
    }
    Err(io::Error::other("test keyboard not classified by udev"))
}

fn report(hid: &mut File, usb: bool, modifiers: u8, usage: u8) -> io::Result<()> {
    let mut data = [0; 14];
    data[..4].copy_from_slice(&INPUT2.to_ne_bytes());
    data[4..6].copy_from_slice(&8u16.to_ne_bytes());
    data[6] = modifiers;
    data[8] = usage;
    if usb {
        if text(Path::new(GADGET).join("UDC")) != DUMMY {
            return Err(io::Error::other("loopback disconnected"));
        }
        send(hid, &data[6..])
    } else {
        send(hid, &data)
    }
}

fn expect(event: &mut File, keys: &[u16], value: i32) -> io::Result<()> {
    let mut expected = keys.to_vec();
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        // arm64 input_event starts with a 16-byte timeval.
        let mut data = [0u8; 24];
        match event.read(&mut data) {
            Ok(24) => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(WAIT);
                continue;
            }
            Err(e) => return Err(e),
            _ => return Err(io::Error::other("short input event")),
        }
        let kind = u16::from_ne_bytes([data[16], data[17]]);
        let code = u16::from_ne_bytes([data[18], data[19]]);
        if kind == 0 && code == 0 && expected.is_empty() {
            return Ok(());
        }
        if kind != 1 {
            continue;
        }
        let val = i32::from_ne_bytes(data[20..].try_into().unwrap());
        let Some(i) = expected.iter().position(|k| *k == code && val == value) else {
            return Err(io::Error::other("unexpected synthetic key transition"));
        };
        expected.remove(i);
    }
    Err(io::Error::other("missing synthetic key transition"))
}

fn main() -> io::Result<()> {
    let tag = format!("clover-{}", text("/proc/sys/kernel/random/uuid"));
    if tag.len() != 43 {
        return Err(io::Error::other("no test identifier"));
    }
    let usb = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--usb-loopback") => true,
        _ => return Err(io::Error::other("expected --usb-loopback or no argument")),
    };
    let (guard, mut hid) = if usb {
        let (guard, hid) = loopback(&tag)?;
        (Some(guard), hid)
    } else {
        let mut hid = OpenOptions::new().write(true).open("/dev/uhid")?;
        create(&mut hid, &tag)?;
        (None, hid)
    };
    let mut event = grab_own_keyboard(&tag, usb)?;
    // HID usages -> Linux key codes. Check both key down and key up.
    let cases: &[(u8, u8, &[u16])] = &[
        (0, 4, &[30]),
        (0, 5, &[48]),
        (0, 6, &[46]), // abc
        (0, 30, &[2]),
        (0, 31, &[3]),
        (0, 32, &[4]), // 123
        (0, 42, &[14]),
        (0, 76, &[111]),
        (0, 40, &[28]),
        (0, 43, &[15]), // BS, Del, Enter, Tab
        (0, 80, &[105]),
        (0, 79, &[106]),
        (0, 82, &[103]),
        (0, 81, &[108]),
        (2, 4, &[42, 30]),
        (1, 44, &[29, 57]),
        (8, 40, &[125, 28]), // Shift+A, Ctrl+Space, Super+Enter
    ];
    for &(modifiers, usage, codes) in cases {
        report(&mut hid, usb, modifiers, usage)?;
        expect(&mut event, codes, 1)?;
        report(&mut hid, usb, 0, 0)?;
        expect(&mut event, codes, 0)?;
    }
    // Destroy the keyboard before releasing the exclusive event reader.
    drop(hid);
    drop(guard);
    drop(event);
    println!(
        "{} keyboard classified by udev, {} press/release cases passed",
        if usb { "USB loopback" } else { "UHID" },
        cases.len()
    );
    Ok(())
}
