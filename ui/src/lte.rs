//! LTE session controller for the eight-inch clover LTE. Only restore a previously confirmed, non-roaming session.
mod ims;
mod qmi;
mod qrtr;
use std::{
    cell::Cell,
    env, fs,
    net::Ipv4Addr,
    os::{
        fd::AsRawFd,
        unix::{fs::MetadataExt, process::CommandExt},
    },
    path::Path,
    process::{Command, Stdio},
    rc::Rc,
    thread::sleep,
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "/sys/class/net/rmnet_ipa0/device";
const PROFILE: &str = "Clover-LTE";
const LINK: &str = "clover4g";
const PID: &str = "/run/clover-live.pid";
const EXE: &str = "/usr/local/sbin/clover-lte";
fn run(cmd: &str, args: &[&str]) -> Result<String> {
    let out = Command::new("/usr/bin/timeout")
        .arg("22")
        .arg(cmd)
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(format!("{cmd} operation failed").into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn nm(args: &[&str]) -> Result<String> {
    run("nmcli", args)
}
fn ip(args: &[&str]) -> Result<String> {
    run("ip", args)
}
fn modem(arg: &str) -> Result<String> {
    run("qmicli", &["-d", "qrtr://0", arg])
}
fn prop(key: &str) -> Result<String> {
    Ok(fs::read_to_string(Path::new(BASE).join(key))?
        .trim()
        .to_string())
}
fn check_device() -> Result<()> {
    if fs::read("/proc/device-tree/model")? != b"Xiaomi Mi Pad 4 LTE\0"
        || prop("version")? != "2.6L"
    {
        return Err("需要 8 英寸 LTE 版及 IPA2 内核".into());
    }
    for name in ["feature/rx_offload", "feature/tx_offload"] {
        if prop(name)? != "MAP" {
            return Err("Expected plain QMAP".into());
        }
    }
    Ok(())
}
fn registered(s: &str) -> Result<bool> {
    if ![
        "Registration state: 'registered'",
        "PS: 'attached'",
        "'lte'",
    ]
    .iter()
    .all(|x| s.contains(x))
    {
        return Ok(false);
    }
    if !s.contains("Roaming status: 'off'") {
        return Err("未确认非漫游，停止拨号".into());
    }
    Ok(true)
}
fn parse_apn(text: &str) -> Result<String> {
    let apn = text
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("APN"))
        .map(|(_, v)| v.trim())
        .unwrap_or("");
    if !(1..=100).contains(&apn.len())
        || !apn
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'.' | b'_' | b'-'))
        || matches!(
            apn.to_ascii_lowercase().as_str(),
            "ims" | "sos" | "emergency"
        )
    {
        return Err("未发现可用的运营商数据接入点".into());
    }
    Ok(apn.to_owned())
}
fn bring_online() -> Result<()> {
    check_device()?;
    if !modem("--uim-get-card-status")?.contains("Card state: 'present'") {
        return Err("未检测到 SIM 卡".into());
    }
    if !modem("--dms-get-operating-mode")?.contains("Mode: 'online'") {
        modem("--dms-set-operating-mode=online")?;
    }
    Ok(())
}
fn prepare() -> Result<String> {
    bring_online()?;
    for attempt in 1..=20 {
        if registered(&modem("--nas-get-serving-system")?)? {
            break;
        }
        if attempt == 20 {
            return Err("等待 LTE 注册超时".into());
        }
        sleep(Duration::from_secs(1))
    }
    let apn = parse_apn(&modem("--wds-get-lte-attach-parameters")?)?;
    let ep = "ep-type=embedded,ep-iface-number=1";
    let mut fmt = modem(&format!("--wda-get-data-format={ep}")).unwrap_or_default();
    if !fmt.contains("Link layer protocol") {
        // The modem's TX is the IPA receive endpoint.
        let rx = prop("endpoint_id/modem_tx")?.parse::<u32>()?;
        let tx = prop("endpoint_id/modem_rx")?.parse::<u32>()?;
        modem(&format!("--dpm-open-port=hw-data-ep-type=embedded,hw-data-ep-iface-number=1,hw-data-rx-id={rx},hw-data-tx-id={tx}"))?;
    }
    let plain = |s: &str| s.matches("'qmap'").count() == 2 && s.contains("'raw-ip'");
    if !plain(&fmt) {
        fmt=modem(&format!("--wda-set-data-format={ep},link-layer-protocol=raw-ip,ul-protocol=qmap,dl-protocol=qmap,dl-datagram-max-size=8192,dl-max-datagrams=8"))?;
    }
    if !plain(&fmt) {
        return Err("Modem did not accept plain QMAP".into());
    }
    Ok(apn)
}
struct Lease {
    address: String,
    gateway: String,
    dns: String,
}
impl Lease {
    fn new(addr: u32, mask: u32, gw: u32, servers: [Option<u32>; 2]) -> Result<Self> {
        let dns = servers
            .into_iter()
            .flatten()
            .filter(|v| *v != 0)
            .map(|v| Ipv4Addr::from(v).to_string())
            .collect::<Vec<_>>()
            .join(",");
        if addr == 0
            || gw == 0
            || mask == 0
            || (!mask).leading_zeros() != mask.count_ones()
            || addr & mask != gw & mask
            || dns.is_empty()
        {
            return Err("Invalid IPv4 settings".into());
        }
        Ok(Self {
            address: format!("{}/{}", Ipv4Addr::from(addr), mask.leading_ones()),
            gateway: Ipv4Addr::from(gw).to_string(),
            dns,
        })
    }
}
fn active() -> Result<bool> {
    Ok(nm(&["-t", "-f", "NAME,DEVICE", "con", "show", "--active"])?
        .lines()
        .any(|s| s == "Clover-LTE:clover4g"))
}
fn configure(
    lease: Lease,
    options: &[String],
    events: &glib::MainLoop,
    stopping: &Cell<bool>,
    lost: &Rc<Cell<bool>>,
) -> Result<()> {
    if stopping.get() {
        return Ok(());
    }
    let opt = |name: &str| options.iter().any(|s| s == name);
    nm(&["device", "set", LINK, "managed", "yes"])?;
    nm(&[
        "connection",
        "add",
        "save",
        "no",
        "type",
        "generic",
        "ifname",
        LINK,
        "con-name",
        PROFILE,
        "connection.autoconnect",
        "no",
        "connection.metered",
        if opt("--unmetered") { "no" } else { "yes" },
        "ipv4.method",
        "manual",
        "ipv4.addresses",
        &lease.address,
        "ipv4.gateway",
        &lease.gateway,
        "ipv4.route-metric",
        if opt("--prefer-lte") { "50" } else { "1500" },
        "ipv4.dns",
        &lease.dns,
        "ipv6.method",
        "disabled",
    ])?;
    let up = nm(&[
        "--wait",
        "15",
        "connection",
        "up",
        "id",
        PROFILE,
        "ifname",
        LINK,
    ]);
    if up.is_ok() && !stopping.get() {
        // Suspend removes NM's IPv4 configuration while the WDS session
        // and its lease stay alive. Allow NM to reapply that same lease.
        // This RAM-only profile belongs to the session and is removed
        // on disconnect. Never create another WDS link on resume.
        if nm(&[
            "connection",
            "modify",
            "--temporary",
            "id",
            PROFILE,
            "connection.autoconnect",
            "yes",
            "connection.autoconnect-retries",
            "2",
        ])
        .is_err()
        {
            eprintln!("LTE profile resume unavailable");
        }
        println!("LTE connected");
        // Never let an unavailable IMS service interrupt internet access.
        let _ims = ImsSession::start(None).map_err(|_| eprintln!("IMS unavailable"));
        if !stopping.get() {
            let watch = modem_watch(events, lost.clone());
            events.run();
            if let Some(id) = watch {
                id.remove()
            }
        }
    }
    let cleanup = nm(&["connection", "delete", "id", PROFILE]);
    up?;
    cleanup?;
    Ok(())
}
const IMS_LINK: &str = "cloverims";
fn ims_active() -> bool {
    Path::new("/sys/class/net/cloverims").exists()
}
struct ImsSession {
    stop: Option<std::os::unix::net::UnixStream>,
    worker: Option<std::thread::JoinHandle<std::io::Result<()>>>,
}
impl Drop for ImsSession {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            if !matches!(worker.join(), Ok(Ok(()))) {
                eprintln!("IMS service stopped unexpectedly")
            }
        }
        if ip(&["link", "del", IMS_LINK]).is_err() {
            eprintln!("IMS interface cleanup failed")
        }
    }
}
impl ImsSession {
    fn start(quit_on_exit: Option<glib::MainLoop>) -> Result<Self> {
        ip(&[
            "link",
            "add",
            "link",
            "rmnet_ipa0",
            "name",
            IMS_LINK,
            "type",
            "rmnet",
            "mux_id",
            "2",
        ])?;
        let mut session = Self {
            stop: None,
            worker: None,
        };
        nm(&["device", "set", IMS_LINK, "managed", "no"])?;
        // IMS needs IPv6 neighbor discovery, but must never become
        // the host's default gateway, even in the absence of Wi-Fi.
        fs::write("/proc/sys/net/ipv6/conf/cloverims/accept_ra_defrtr", "0")?;
        ip(&["link", "set", IMS_LINK, "mtu", "1420", "up"])?;
        let (stop, control) = std::os::unix::net::UnixStream::pair()?;
        session.stop = Some(stop);
        session.worker = Some(std::thread::Builder::new().name("ims-data".into()).spawn(
            move || {
                let result = ims::serve(control);
                if let Some(main) = quit_on_exit {
                    glib::idle_add_once(move || main.quit());
                }
                result
            },
        )?);
        Ok(session)
    }
}
// A modem subsystem restart unregisters rmnet_ipa0 and destroys its mux
// links, but the old GLib session can otherwise keep its lock forever.
// Listen for link events, not packets. Never trust the message as a command:
// verify the kernel's own interface index, including rapid remove/re-add.
fn modem_watch(events: &glib::MainLoop, lost: Rc<Cell<bool>>) -> Option<glib::SourceId> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let index = || unsafe { libc::if_nametoindex(c"rmnet_ipa0".as_ptr()) };
    let before = index();
    if before == 0 {
        return None;
    }
    let fd = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            libc::NETLINK_ROUTE,
        )
    };
    if fd < 0 {
        return None;
    }
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as _;
    addr.nl_groups = libc::RTMGRP_LINK as _;
    if unsafe {
        libc::bind(
            fd,
            (&addr as *const libc::sockaddr_nl).cast(),
            std::mem::size_of_val(&addr) as _,
        )
    } != 0
    {
        return None;
    }
    let main = events.clone();
    Some(glib::source::unix_fd_add_local(
        fd,
        glib::IOCondition::IN,
        move |fd, _| {
            let _keep = &socket;
            let mut buf = [0u8; 1024];
            unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if before != index() {
                lost.set(true);
                main.quit();
            }
            glib::ControlFlow::Continue
        },
    ))
}
fn retry_allowed(lost: bool, stopping: bool, owner: bool, policy_matches: bool) -> bool {
    lost && !stopping && owner && policy_matches
}
#[test]
fn restart_only_after_parent_loss() {
    assert!(retry_allowed(true, false, true, true));
    assert!(!retry_allowed(false, false, true, true));
    assert!(!retry_allowed(true, true, true, true));
    assert!(!retry_allowed(true, false, false, true));
    assert!(!retry_allowed(true, false, true, false));
}
fn session(options: &[String]) -> Result<()> {
    let session_lock = lock("/run/clover-session.lock")?;
    if ims_active()
        || Path::new("/sys/class/net/clover4g").exists()
        || nm(&["-t", "-f", "NAME", "con"])?
            .lines()
            .any(|l| l == PROFILE)
    {
        return Err("Existing network interface or profile".into());
    }
    let apn = prepare()?;
    let events = glib::MainLoop::new(None, false);
    let stopping = Rc::new(Cell::new(false));
    let lost = Rc::new(Cell::new(false));
    for sig in [libc::SIGINT, libc::SIGTERM] {
        let stop = stopping.clone();
        let main = events.clone();
        glib::unix_signal_add_local(sig, move || {
            stop.set(true);
            main.quit();
            glib::ControlFlow::Continue
        });
    }
    ip(&["link", "set", "rmnet_ipa0", "up"])?;
    let result = (|| -> Result<()> {
        if options.iter().any(|v| v == "--sms-only") {
            let _ims = ImsSession::start(Some(events.clone()))?;
            if !stopping.get() {
                let watch = modem_watch(&events, lost.clone());
                events.run();
                if let Some(id) = watch {
                    id.remove()
                }
            }
            return Ok(());
        }
        ip(&[
            "link",
            "add",
            "link",
            "rmnet_ipa0",
            "name",
            LINK,
            "type",
            "rmnet",
            "mux_id",
            "1",
        ])?;
        let connected = ip(&["link", "set", LINK, "mtu", "1420", "up"]).and_then(|_| {
            qmi::with_link(&apn, |lease| {
                configure(lease, options, &events, &stopping, &lost)
            })
        });
        let _ = ip(&["link", "del", LINK]);
        connected
    })();
    let _ = ip(&["link", "set", "rmnet_ipa0", "down"]);
    drop(session_lock);
    if lost.get() {
        {
            let _guard = lock("/run/clover-lte.lock")?;
            if !retry_allowed(
                lost.get(),
                stopping.get(),
                session_pid() == Some(std::process::id() as i32),
                requested().is_some_and(|v| policy(&v).ok() == policy(options).ok()),
            ) {
                return result;
            }
            // One recovery per boot. Reuse the same non-roaming, saved-intent
            // checks as login, with no persistent watchdog or restart loop.
            fs::File::create_new("/run/clover-modem-recovery")?;
            fs::remove_file(PID)?;
        }
        return restore();
    }
    result
}
fn lock(file: &str) -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(file)?;
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("4G 操作进行中".into());
    }
    Ok(f)
}
fn is_session(cmdline: &[u8], exe: &Path) -> bool {
    let mut args = cmdline.split(|b| *b == 0);
    if args.next() != Some(EXE.as_bytes()) || args.next() != Some(b"session".as_slice()) {
        return false;
    }
    // argv[0] is the launcher, but /proc/PID/exe resolves both symlinks.
    // The running session can outlive a slot switch or a binary replacement.
    let Some(path) = exe.to_str() else {
        return false;
    };
    matches!(
        path.strip_suffix(" (deleted)").unwrap_or(path),
        EXE | "/usr/local/lib/clover/slot-a/clover-lte" | "/usr/local/lib/clover/slot-b/clover-lte"
    )
}
fn session_pid() -> Option<i32> {
    let pid = fs::read_to_string(PID).ok()?.trim().parse::<i32>().ok()?;
    if pid < 2 {
        return None;
    }
    let path = format!("/proc/{pid}");
    if fs::metadata(&path).ok()?.uid() != 0 {
        return None;
    }
    let bytes = fs::read(format!("{path}/cmdline")).ok()?;
    let exe = fs::read_link(format!("{path}/exe")).ok()?;
    is_session(&bytes, &exe).then_some(pid)
}
fn start(options: &[String]) -> Result<()> {
    check_device()?;
    let log = fs::File::create("/run/clover-lte.log")?;
    let mut cmd = Command::new(EXE);
    cmd.arg("session")
        .args(options)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let mut child = cmd.spawn()?;
    if let Err(e) = fs::write(PID, child.id().to_string()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    for _ in 0..100 {
        if child.try_wait()?.is_some() {
            let _ = fs::remove_file(PID);
            return Err("连接失败，详见 /run/clover-lte.log".into());
        }
        let sms = options == ["--sms-only"];
        let connected = if sms {
            ims_active()
        } else {
            active().unwrap_or(false)
        };
        if connected {
            println!(
                "{}",
                if sms {
                    "短信专用连接已开启"
                } else {
                    "4G 已连接"
                }
            );
            return Ok(());
        }
        sleep(Duration::from_secs(1))
    }
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    Err("连接超时".into())
}
const PREFS: &str = "/var/lib/clover/mobile";
fn policy(args: &[String]) -> Result<String> {
    if args == ["--sms-only"] {
        return Ok("sms".into());
    }
    if !args
        .iter()
        .all(|s| matches!(s.as_str(), "--prefer-lte" | "--unmetered"))
    {
        return Err("invalid mobile policy".into());
    }
    Ok(format!(
        "data {} {}",
        u8::from(args.iter().any(|s| s == "--prefer-lte")),
        u8::from(args.iter().any(|s| s == "--unmetered"))
    ))
}
fn decode_policy(value: &str) -> Option<Vec<String>> {
    if value == "sms" {
        return Some(vec!["--sms-only".into()]);
    }
    let ["data", prefer @ ("0" | "1"), free @ ("0" | "1")] =
        value.split(' ').collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let mut args = vec![];
    if prefer == "1" {
        args.push("--prefer-lte".into())
    }
    if free == "1" {
        args.push("--unmetered".into())
    }
    Some(args)
}
fn remember(value: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let file = Path::new(PREFS);
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir)?;
    let temp = file.with_extension("new");
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&temp)?;
    out.write_all(value.as_bytes())?;
    out.sync_all()?;
    fs::rename(temp, file)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
fn requested() -> Option<Vec<String>> {
    let meta = fs::symlink_metadata(PREFS).ok()?;
    if !meta.is_file() || meta.uid() != 0 || meta.mode() & 0o077 != 0 || meta.len() > 32 {
        return None;
    }
    decode_policy(&fs::read_to_string(PREFS).ok()?)
}
fn restore() -> Result<()> {
    let Some(args) = requested() else {
        return Ok(());
    };
    // Wait outside the command lock. Recheck the preference under the lock
    // so a manual disconnect during startup wins over delayed registration.
    let until = std::time::Instant::now() + Duration::from_secs(75);
    let mut online = false;
    while std::time::Instant::now() < until {
        if requested().as_ref() != Some(&args) || session_pid().is_some() {
            return Ok(());
        }
        if !online && check_device().is_ok() && nm(&["-t", "-f", "RUNNING", "general"]).is_ok() {
            let _guard = lock("/run/clover-lte.lock")?;
            if requested().as_ref() != Some(&args) || session_pid().is_some() {
                return Ok(());
            }
            // After warm reboot the modem can remain in DMS shutting-down
            // until brought online, just like a manual connect.
            online = bring_online().is_ok();
        }
        if online
            && modem("--nas-get-serving-system").is_ok_and(|s| registered(&s).unwrap_or(false))
        {
            let _guard = lock("/run/clover-lte.lock")?;
            if requested().as_ref() == Some(&args) && session_pid().is_none() {
                return start(&args);
            }
            return Ok(());
        }
        sleep(Duration::from_secs(1));
    }
    Err("未就绪或不在本地网络，跳过自动连接".into())
}
#[test]
fn startup_policy() {
    for value in ["sms", "data 0 0", "data 0 1", "data 1 0", "data 1 1"] {
        assert_eq!(policy(&decode_policy(value).unwrap()).unwrap(), value);
    }
    for bad in [
        "off",
        "",
        "data",
        "data 0 2",
        "data 1 0 --sms-only",
        "sms --prefer-lte",
        "data 0 1\n",
    ] {
        assert!(decode_policy(bad).is_none())
    }
}
fn main() -> Result<()> {
    env::set_var("PATH", "/usr/local/sbin:/usr/sbin:/usr/bin:/sbin:/bin");
    env::set_var("LC_ALL", "C");
    unsafe {
        libc::umask(0o077);
    }
    let mut args = env::args().skip(1);
    let arg = args.next().unwrap_or_else(|| "status".into());
    let options = args.collect::<Vec<_>>();
    if !options.is_empty()
        && !(matches!(arg.as_str(), "on" | "session") && options == ["--sms-only"])
        && (!matches!(arg.as_str(), "on" | "session")
            || options
                .iter()
                .any(|x| !matches!(x.as_str(), "--prefer-lte" | "--unmetered")))
    {
        return Err("Invalid connection options".into());
    }
    if arg == "--verify" {
        return Ok(());
    }
    if arg == "check" {
        check_device()?;
        println!("IPA 2.6L · QMAP");
        return Ok(());
    }
    if arg == "status" {
        println!(
            "{}",
            match (active()?, ims_active()) {
                (true, true) => "4G 已连接 · IMS 接口已开启",
                (true, false) => "4G 已连接",
                (false, true) if Path::new("/sys/class/net/clover4g").exists() =>
                    "4G 路由未就绪 · IMS 接口已开启",
                (false, true) => "短信专用连接已开启",
                (false, false) => "4G 未连接",
            }
        );
        return Ok(());
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err("Use sudo".into());
    }
    if arg == "restore" {
        return restore();
    }
    if arg == "session" {
        return session(&options);
    }
    let _guard = lock("/run/clover-lte.lock")?;
    let pid = session_pid();
    let op = if arg == "sms-off" {
        if !ims_active() || Path::new("/sys/class/net/clover4g").exists() {
            return Err("未开启短信专用模式".into());
        }
        "off"
    } else if arg == "toggle" {
        if pid.is_some() {
            "off"
        } else {
            "on"
        }
    } else {
        arg.as_str()
    };
    match (op, pid) {
        ("on", None) => {
            let value = policy(&options)?;
            start(&options)?;
            remember(&value)
        }
        ("off", Some(pid)) => {
            if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            for _ in 0..80 {
                if session_pid() != Some(pid) {
                    let _ = fs::remove_file(PID);
                    remember("off")?;
                    println!("移动数据已断开");
                    return Ok(());
                }
                sleep(Duration::from_millis(500))
            }
            Err("断开超时".into())
        }
        ("off", None) if !active()? && !ims_active() => remember("off"),
        ("on", Some(_))
            if options == ["--sms-only"]
                && ims_active()
                && !Path::new("/sys/class/net/clover4g").exists() =>
        {
            Ok(())
        }
        ("on", Some(_)) if options != ["--sms-only"] && active()? => {
            println!("4G 已连接");
            Ok(())
        }
        _ => Err("连接状态不匹配，未更改现有连接".into()),
    }
}
#[test]
fn session_across_updates() {
    let args = b"/usr/local/sbin/clover-lte\0session\0--prefer-lte\0";
    for path in [
        EXE,
        "/usr/local/lib/clover/slot-a/clover-lte",
        "/usr/local/lib/clover/slot-b/clover-lte",
    ] {
        assert!(is_session(args, Path::new(path)));
        assert!(is_session(args, Path::new(&format!("{path} (deleted)"))));
    }
    for path in [
        "/tmp/clover-lte",
        "/usr/local/lib/clover/slot-c/clover-lte",
        "/usr/local/lib/clover/slot-a/clover-lte.old",
        "/usr/local/lib/clover/slot-b/clover-lte (deleted) (deleted)",
    ] {
        assert!(!is_session(args, Path::new(path)));
    }
    assert!(!is_session(b"/tmp/clover-lte\0session\0", Path::new(EXE)));
    assert!(!is_session(
        b"/usr/local/sbin/clover-lte\0on\0",
        Path::new(EXE)
    ));
    assert!(!is_session(b"", Path::new(EXE)));
}
#[test]
fn carrier_policy() {
    let reg = "Registration state: 'registered'\n PS: 'attached'\n'lte'";
    assert!(registered(reg).is_err());
    assert!(registered(&format!("{reg}\nRoaming status: 'off'")).unwrap());
    assert!(!registered("unregistered").unwrap());
    assert_eq!(parse_apn("  APN: data.apn-1").unwrap(), "data.apn-1");
    for bad in ["ims", "SOS", "emergency", "bad,extra", "../data", ""] {
        assert!(parse_apn(&format!("APN: {bad}")).is_err())
    }
}
#[test]
fn validate_lease() {
    let good = Lease::new(0xc0000202, 0xffffff00, 0xc0000201, [Some(0x01010101), None]).unwrap();
    assert_eq!(good.address, "192.0.2.2/24");
    for (mask, gw) in [(0xffffff00, 0xc0000301), (0xffff00ff, 0xc0000201)] {
        assert!(Lease::new(0xc0000202, mask, gw, [Some(1), None]).is_err())
    }
    assert!(Lease::new(0xc0000202, 0xffffff00, 0xc0000201, [None, None]).is_err())
}

#[test]
#[ignore = "requires Clover with both mobile internet and IMS registered"]
fn concurrent_mobile_services() {
    // Only observe a connection established by the user. Do not dial or send SMS.
    assert!(active().unwrap() && ims_active());
    for (name, mux) in [(LINK, 1), (IMS_LINK, 2)] {
        let info = ip(&["-d", "-o", "link", "show", name]).unwrap();
        assert!(info
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|a| a[0] == "mux_id" && a[1].parse::<u8>().ok() == Some(mux)));
    }
    for family in ["-4", "-6"] {
        assert!(
            ip(&[family, "route", "show", "table", "all", "default", "dev", IMS_LINK])
                .unwrap()
                .trim()
                .is_empty()
        );
    }
    assert!(nm(&["-g", "IP4.DNS,IP6.DNS", "device", "show", IMS_LINK])
        .unwrap()
        .trim()
        .is_empty());
    let mut ims = qrtr::Client::connect(0x21).unwrap();
    ims.request(0x33, &[(0x10, &0u32.to_le_bytes())]).unwrap();
    for (cmd, tag) in [(0x20, 0x12), (0x21, 0x10)] {
        let state = ims.request(cmd, &[]).unwrap();
        assert_eq!(qrtr::tlv(&state, tag).unwrap(), 2u32.to_le_bytes());
    }
    let nas = qrtr::Client::connect(3)
        .unwrap()
        .request(0x4d, &[])
        .unwrap();
    assert_eq!(qrtr::tlv(&nas, 0x38).unwrap(), 1u32.to_le_bytes());
}
