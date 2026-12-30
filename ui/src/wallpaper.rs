//! A lightweight inotify supervisor. Network and decoding live only in the
//! short-lived refresh process. Replacing the displayed file is atomic.
mod background;
use background::*;
use serde_json::{json, Value};
use std::{
    ffi::{c_char, c_long, c_void, CStr, CString},
    fs, io,
    os::unix::fs::MetadataExt,
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[link(name = "curl")]
extern "C" {
    fn curl_easy_init() -> *mut c_void;
    fn curl_easy_cleanup(h: *mut c_void);
    fn curl_easy_setopt(h: *mut c_void, key: u32, ...) -> i32;
    fn curl_easy_perform(h: *mut c_void) -> i32;
    fn curl_easy_getinfo(h: *mut c_void, key: u32, ...) -> i32;
}
struct Easy(*mut c_void);
impl Drop for Easy {
    fn drop(&mut self) {
        unsafe { curl_easy_cleanup(self.0) }
    }
}
struct Body {
    data: Vec<u8>,
    limit: usize,
}
unsafe extern "C" fn write(data: *const u8, size: usize, count: usize, user: *mut c_void) -> usize {
    let buf = &mut *user.cast::<Body>();
    let Some(n) = size.checked_mul(count) else {
        return 0;
    };
    if n == 0 || n > buf.limit - buf.data.len() {
        return 0;
    }
    buf.data
        .extend_from_slice(std::slice::from_raw_parts(data, n));
    n
}
fn allowed(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(host, _)| {
            host.ends_with(".bing.com")
                && host
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        })
}
fn fetch(url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut next = url.to_owned();
    for _ in 0..4 {
        if !allowed(&next) {
            return Err("Unexpected wallpaper host".into());
        }
        let uri = CString::new(next)?;
        let mut body = Body {
            data: Vec::new(),
            limit,
        };
        // A single synchronous transfer borrows the buffer. libcurl checks TLS
        // certificates by default. Check every redirect before connecting.
        unsafe {
            let h = curl_easy_init();
            if h.is_null() {
                return Err("libcurl unavailable".into());
            }
            let _handle = Easy(h);
            const URL: u32 = 10002;
            const TIMEOUT: u32 = 13;
            const WRITEFUNCTION: u32 = 20011;
            const WRITEDATA: u32 = 10001;
            const RESPONSE_CODE: u32 = 0x200002;
            const REDIRECT_URL: u32 = 0x10001f;
            let mut status: c_long = 0;
            if curl_easy_setopt(h, URL, uri.as_ptr()) != 0
                || curl_easy_setopt(h, TIMEOUT, 15 as c_long) != 0
                || curl_easy_setopt(h, WRITEFUNCTION, write as *const c_void) != 0
                || curl_easy_setopt(h, WRITEDATA, &mut body as *mut Body) != 0
                || curl_easy_perform(h) != 0
                || curl_easy_getinfo(h, RESPONSE_CODE, &mut status as *mut c_long) != 0
            {
                return Err("Bing request failed".into());
            }
            if status == 200 {
                return Ok(body.data);
            }
            let mut redirect: *const c_char = std::ptr::null();
            if !(300..400).contains(&status)
                || curl_easy_getinfo(h, REDIRECT_URL, &mut redirect as *mut _) != 0
                || redirect.is_null()
            {
                return Err("Bing returned no image".into());
            }
            next = CStr::from_ptr(redirect).to_str()?.to_owned();
        }
    }
    Err("Too many redirects".into())
}
fn refresh() -> Result<()> {
    if is_local() {
        return Ok(());
    }
    let stamp = daily().with_file_name("credit.json");
    let today = glib::DateTime::now_local()?.format("%F")?.to_string();
    if daily().is_file()
        && fs::read(&stamp)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .is_some_and(|v| v["checked"].as_str() == Some(&today))
    {
        return Ok(());
    }
    let info: Value = serde_json::from_slice(&fetch(
        "https://cn.bing.com/HPImageArchive.aspx?format=js&idx=0&n=1&mkt=zh-CN",
        256 * 1024,
    )?)?;
    let entry = &info["images"][0];
    let path = entry["url"]
        .as_str()
        .filter(|p| p.starts_with("/th?id=OHR."))
        .ok_or("Missing daily image")?;
    if is_local() {
        return Ok(());
    }
    let jpeg = fetch(&format!("https://cn.bing.com{path}"), 8 * 1024 * 1024)?;
    if !jpeg.starts_with(&[255, 216]) || !jpeg.ends_with(&[255, 217]) {
        return Err("Invalid JPEG".into());
    }
    validate(&jpeg, 1200, 720)?;
    if fs::read(daily()).ok().as_ref() != Some(&jpeg) {
        atomic(&daily(), &jpeg)?
    }
    atomic(
        &stamp,
        json!({"checked":today,"date":entry["startdate"],"credit":entry["copyright"],"url":path})
            .to_string()
            .as_bytes(),
    )?;
    Ok(())
}
fn display(path: &std::path::Path) -> io::Result<Child> {
    let mut cmd = Command::new("/usr/bin/swaybg");
    if path.is_file() {
        cmd.arg("-i").arg(path).args(["-m", "fill"]);
    } else {
        cmd.args(["-c", "#26566d"]);
    }
    // No orphaned background after the supervisor's session ends.
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    cmd.spawn()
}
fn serve() -> Result<()> {
    use gio::prelude::*;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    let config = preference().parent().unwrap().to_path_buf();
    fs::create_dir_all(&config)?;
    let watcher = gio::File::for_path(config)
        .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)?;
    let events = glib::MainLoop::new(None, false);
    let last = RefCell::new(None::<(PathBuf, u64)>);
    let current = RefCell::new(None::<Child>);
    let update = Rc::new(move || {
        let path = active();
        let id = (
            path.clone(),
            fs::metadata(&path).map(|v| v.ino()).unwrap_or(0),
        );
        if last.borrow().as_ref() == Some(&id) {
            return;
        }
        if let Ok(mut next) = display(&path) {
            std::thread::sleep(Duration::from_millis(300));
            if matches!(next.try_wait(), Ok(None)) {
                if let Some(mut child) = current.replace(Some(next)) {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                last.replace(Some(id));
            }
        }
    });
    let due = Rc::new(Cell::new(Instant::now()));
    let busy = Rc::new(Cell::new(false));
    let check = Rc::new(move || {
        update();
        if is_local() || busy.get() || Instant::now() < due.get() {
            return;
        }
        busy.set(true);
        let (done, deadline, show) = (busy.clone(), due.clone(), update.clone());
        glib::MainContext::default().spawn_local(async move {
            let ok = gio::spawn_blocking(|| {
                Command::new("/usr/local/bin/clover-bing")
                    .status()
                    .is_ok_and(|s| s.success())
            })
            .await
            .unwrap_or(false);
            done.set(false);
            deadline.set(Instant::now() + Duration::from_secs(if ok { 3600 } else { 600 }));
            show()
        });
    });
    check();
    let changed = check.clone();
    watcher.connect_changed(move |_, f, other, _| {
        if [Some(f), other]
            .into_iter()
            .flatten()
            .any(|file| file.path() == Some(preference()))
        {
            changed()
        }
    });
    glib::timeout_add_seconds_local(600, move || {
        check();
        glib::ControlFlow::Continue
    });
    events.run();
    Ok(())
}
fn main() -> Result<()> {
    unsafe {
        libc::umask(0o077);
    }
    if std::env::args().nth(1).as_deref() == Some("--verify") {
        return Ok(());
    }
    if std::env::args()
        .next()
        .is_some_and(|s| s.ends_with("clover-bing"))
    {
        refresh()
    } else {
        serve()
    }
}
#[test]
fn restrict_hosts() {
    assert!(allowed("https://cn.bing.com/th?id=OHR.test"));
    for url in [
        "http://cn.bing.com/",
        "https://cn.bing.com.invalid/",
        "https://other@cn.bing.com/",
    ] {
        assert!(!allowed(url))
    }
}
