//! Fixed records only. Neither the ramdisk nor any device-specific data is distributed.
use super::*;
use std::{
    collections::BTreeMap,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt},
    path::PathBuf,
    process::Stdio,
};
pub(super) const NAME: &str = "cloverlte-ota-v2.bin";
const SIZE: usize = 64 << 20;
const STOCK: &str = "41836f219f6f48b9e8c63e001f9ea5e793d278c4c9ca7365d61074b95c848443";
const SLEEP: &str = "etc/sleep-inhibitor.conf";
const INPUTS: &[&str] = &[
    ASSET,
    "release",
    "Image.gz",
    "clover.dtb",
    "stage.py",
    "bt.py",
    "clover-session",
    "clover-stability",
    "autostart",
    "ipa-boot.sh",
    "otg-start.sh",
    "mobile-start.sh",
    "bt-start.sh",
    "stability-start.sh",
    "ui.sh",
    "sleep-inhibitor.conf",
];
const SERVICES: &[(&str, &str)] = &[
    ("clover-session", "usr/local/libexec/clover-session"),
    ("clover-stability", "usr/local/sbin/clover-stability"),
    ("autostart", "etc/xdg/labwc/autostart"),
    ("ipa-boot.sh", "etc/init.d/clover-ipa-boot"),
    ("otg-start.sh", "etc/local.d/clover-usb.start"),
    ("mobile-start.sh", "etc/local.d/clover-mobile.start"),
    ("bt-start.sh", "etc/local.d/clover-bt.start"),
    ("stability-start.sh", "etc/local.d/clover-stability.start"),
    ("ui.sh", "usr/local/bin/clover-dock"),
    ("ui.sh", "usr/local/bin/clover-settings"),
    ("ui.sh", "usr/local/bin/clover-keyboard"),
    ("ui.sh", "usr/local/bin/clover-touch-check"),
    ("ui.sh", "usr/local/bin/clover-camera"),
    ("ui.sh", "usr/local/bin/clover-sms"),
    ("sleep-inhibitor.conf", SLEEP),
];
const REQUIRED: &[&str] = &[
    "extra/clover-pd.ko",
    "modules.builtin",
    "modules.builtin.modinfo",
    "modules.order",
];

fn require(ok: bool, msg: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(msg.into())
    }
}
fn read(path: impl AsRef<Path>) -> Result<String> {
    Ok(fs::read_to_string(path)?.trim().into())
}
fn private(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    let st = path.symlink_metadata()?;
    require(
        st.is_dir() && st.mode() & 0o077 == 0 && st.uid() == unsafe { libc::geteuid() },
        "private directory",
    )
}
fn sync(dir: &Path) -> Result<()> {
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
fn replace(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let temp = path.with_file_name(format!(
        ".{}.ota-new",
        path.file_name().unwrap().to_string_lossy()
    ));
    if temp.try_exists()? {
        fs::remove_file(&temp)?;
    }
    write_file(&temp, data, mode)?;
    fs::rename(temp, path)?;
    sync(path.parent().unwrap())
}
fn command(name: &str) -> Command {
    let mut c = Command::new(name);
    c.env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null());
    c
}
fn checked(c: &mut Command) -> Result<String> {
    let out = c.output()?;
    require(out.status.success(), "system prerequisite")?;
    Ok(String::from_utf8(out.stdout)?.trim().into())
}

// Cache at most one asset. Only a complete digest match may reach a parser.
fn resume(path: &Path, a: &Asset, mut fetch: impl FnMut(usize) -> Result<bool>) -> Result<Vec<u8>> {
    for attempt in 0..=3 {
        let mut size = if path.try_exists()? {
            let st = path.symlink_metadata()?;
            require(st.is_file() && st.nlink() == 1, "cache file")?;
            st.len() as usize
        } else {
            0
        };
        if size >= a.size {
            if size == a.size {
                let bytes = fs::read(path)?;
                if hash(&bytes) == a.sha {
                    return Ok(bytes);
                }
            }
            fs::remove_file(path)?;
            if attempt > 0 {
                return Err("invalid digest".into());
            }
            size = 0;
        }
        if attempt == 3 {
            break;
        }
        if !fetch(size)? && path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    Err("interrupted download".into())
}
// The settings window owns a pipe. The only accepted input is P while
// downloading. Once the payload is verified there is no cancellation point.
fn pause_requested() -> bool {
    use std::io::IsTerminal;
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    if std::io::stdin().is_terminal()
        || unsafe { libc::poll(&mut fd, 1, 0) } != 1
        || fd.revents & libc::POLLIN == 0
    {
        return false;
    }
    let mut byte = [0; 1];
    std::io::stdin().read_exact(&mut byte).is_ok() && byte == *b"P"
}
fn transfer(c: &mut Command, part: &Path, total: usize) -> Result<bool> {
    let mut child = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let mut last = None;
    loop {
        if pause_requested() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writeln!(std::io::stdout(), "paused");
            return Err("download paused".into());
        }
        if let Some(status) = child.try_wait()? {
            return Ok(!matches!(status.code(), Some(33 | 36)));
        }
        let have = part.metadata().map_or(0, |m| m.len()).min(total as u64);
        let percent = have * 100 / total as u64;
        if last != Some(percent) {
            let _ = writeln!(std::io::stdout(), "download {percent}");
            last = Some(percent);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

pub(super) fn download(root: &Path, a: &Asset) -> Result<Vec<u8>> {
    let dir = root.join(".ota");
    private(&dir)?;
    let part = dir.join("download");
    let key = dir.join("digest");
    if fs::read_to_string(&key).ok().as_ref() != Some(&a.sha) {
        if part.try_exists()? {
            fs::remove_file(&part)?;
        }
        replace(&key, a.sha.as_bytes(), 0o600)?;
    }
    let name = if a.full { NAME } else { ASSET };
    let url = format!(
        "https://github.com/{REPO}/releases/download/{}/{name}",
        a.tag
    );
    let api =
        a.id.map(|id| format!("https://api.github.com/repos/{REPO}/releases/assets/{id}"));
    let mut attempt = 0;
    resume(&part, a, |offset| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(attempt));
        }
        attempt += 1;
        let mut c = command("/usr/bin/curl");
        c.args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "4",
            "--connect-timeout",
            "12",
            "--max-time",
            "600",
            "--speed-time",
            "30",
            "--speed-limit",
            "512",
            "--max-filesize",
            &a.size.to_string(),
            "-A",
            "Clover-Nura-PC",
        ]);
        if offset > 0 {
            c.args(["-C", "-"]);
        }
        let dest = match (&api, attempt) {
            (Some(endpoint), 1 | 3) => {
                c.args(["-H", "Accept: application/octet-stream"]);
                endpoint
            }
            _ => &url,
        };
        transfer(c.arg("-o").arg(&part).arg(dest), &part, a.size)
    })
}

fn module(name: &str) -> bool {
    REQUIRED.contains(&name)
        || (name.len() <= 240
            && name.starts_with("kernel/")
            && name.ends_with(".ko.zst")
            && name.split('/').all(|p| {
                !p.is_empty()
                    && !p.starts_with('.')
                    && p.bytes()
                        .all(|v| v.is_ascii_alphanumeric() || b".-_+".contains(&v))
            }))
}
fn collect(base: &Path, dir: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let path = e.path();
        let s = path.strip_prefix(base)?.to_str().ok_or("module path")?;
        if e.file_type()?.is_dir() {
            collect(base, &path, out)?;
        } else if module(s) {
            require(e.file_type()?.is_file(), "module type")?;
            out.insert(s.to_owned(), path);
        } else {
            require(
                s.starts_with("modules.") && !s.contains('/'),
                "unknown module",
            )?;
        }
    }
    Ok(())
}
fn push(buf: &mut Vec<u8>, v: &[u8]) -> Result<()> {
    require(
        !v.is_empty() && buf.len() + 4 + v.len() <= LIMIT,
        "asset size",
    )?;
    buf.extend_from_slice(&(v.len() as u32).to_le_bytes());
    buf.extend_from_slice(v);
    Ok(())
}
pub(super) fn pack(dir: &Path, tag: &str) -> Result<()> {
    let mut buf = format!("CLOVER-OTA-2 {tag}\n").into_bytes();
    for f in INPUTS {
        let p = dir.join(f);
        require(p.symlink_metadata()?.is_file(), "input file")?;
        push(&mut buf, &fs::read(p)?)?;
    }
    let base = dir.join("modules");
    require(base.symlink_metadata()?.is_dir(), "module dir")?;
    let mut files = BTreeMap::new();
    collect(&base, &base, &mut files)?;
    for (name, path) in files {
        push(&mut buf, name.as_bytes())?;
        push(&mut buf, &fs::read(path)?)?;
    }
    parse(&buf, tag)?;
    write_file(&dir.join(NAME), &buf, 0o644)
}
fn take<'a>(s: &mut &'a [u8]) -> Result<&'a [u8]> {
    let mut n = [0; 4];
    s.read_exact(&mut n)?;
    let len = u32::from_le_bytes(n) as usize;
    require(len > 0 && len <= s.len(), "invalid record")?;
    let (bytes, rest) = s.split_at(len);
    *s = rest;
    Ok(bytes)
}
struct Bundle<'a> {
    files: BTreeMap<&'static str, &'a [u8]>,
    modules: BTreeMap<&'a str, &'a [u8]>,
    abi: &'a str,
}
fn abi(s: &str) -> bool {
    s.len() < 80
        && s.split_once("-clover-ipa2-").is_some_and(|(v, r)| {
            let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
            v.split('.').count() == 3
                && v.split('.').all(digits)
                && r.split_once('-')
                    .is_some_and(|(a, b)| digits(a) && digits(b))
        })
}
fn parse<'a>(data: &'a [u8], tag: &str) -> Result<Bundle<'a>> {
    require(data.len() <= LIMIT, "oversize")?;
    let mut rest = data
        .strip_prefix(format!("CLOVER-OTA-2 {tag}\n").as_bytes())
        .ok_or("OTA header")?;
    let mut files = BTreeMap::new();
    for &f in INPUTS {
        files.insert(f, take(&mut rest)?);
    }
    unpack(files[ASSET], tag)?;
    let rel = std::str::from_utf8(files["release"])?.trim();
    require(
        abi(rel)
            && files["Image.gz"].starts_with(&[31, 139])
            && files["clover.dtb"].starts_with(&[208, 13, 254, 237]),
        "kernel inputs",
    )?;
    let mut modules = BTreeMap::new();
    while !rest.is_empty() {
        let p = std::str::from_utf8(take(&mut rest)?)?;
        require(
            module(p) && modules.len() < 4096 && modules.insert(p, take(&mut rest)?).is_none(),
            "module record",
        )?;
    }
    require(
        REQUIRED.iter().all(|p| modules.contains_key(p))
            && modules.keys().any(|p| p.starts_with("kernel/")),
        "missing modules",
    )?;
    Ok(Bundle {
        files,
        modules,
        abi: rel,
    })
}
#[derive(Clone)]
struct Device {
    base: PathBuf,
    boot: PathBuf,
    recovery: PathBuf,
    running: String,
}
impl Device {
    fn live() -> Result<Self> {
        require(
            fs::read("/proc/device-tree/model")? == b"Xiaomi Mi Pad 4 LTE\0",
            "model",
        )?;
        let base = PathBuf::from("/");
        let dev = base.metadata()?.dev();
        for p in [ROOT, "/etc", "/usr/lib/modules", "/var/lib", "/boot"] {
            require(fs::metadata(p)?.dev() == dev, "unexpected mount")?;
        }
        let root = fs::canonicalize("/dev/disk/by-partlabel/userdata")?;
        let disk = checked(command("lsblk").args(["-ndo", "PKNAME"]).arg(&root))?;
        require(
            disk.starts_with("mmcblk")
                && disk[6..].bytes().all(|n| n.is_ascii_digit())
                && read(format!("/sys/block/{disk}/device/type"))? == "MMC"
                && root.metadata()?.rdev() == dev
                && checked(command("findmnt").args(["-nro", "FSTYPE", "/"]))? == "ext4",
            "eMMC only",
        )?;
        let uuid = checked(
            command("blkid")
                .args(["-s", "UUID", "-o", "value"])
                .arg(&root),
        )?;
        require(
            uuid.len() == 36
                && read("/proc/cmdline")?
                    .split_ascii_whitespace()
                    .any(|x| x == format!("pmos_root_uuid={uuid}")),
            "UUID",
        )?;
        let part = |label: &str| -> Result<PathBuf> {
            let p = fs::canonicalize(format!("/dev/disk/by-partlabel/{label}"))?;
            require(
                p.metadata()?.file_type().is_block_device()
                    && p != root
                    && checked(command("lsblk").args(["-ndo", "PKNAME"]).arg(&p))? == disk
                    && checked(command("lsblk").args(["-ndo", "PARTLABEL"]).arg(&p))? == label
                    && checked(command("blockdev").arg("--getsize64").arg(&p))? == SIZE.to_string(),
                "partition",
            )?;
            Ok(p)
        };
        let boot = part("boot")?;
        let recovery = part("recovery")?;
        require(boot != recovery, "partition overlap")?;
        let running = read("/proc/sys/kernel/osrelease")?;
        require(
            abi(&running) && Path::new("/usr/lib/modules").join(&running).is_dir(),
            "IPA2 required",
        )?;
        checked(command("/bin/sh").args(["-ec",". /usr/share/boot-deploy/boot-deploy-functions.sh; source_deviceinfo; source_boot_deploy_config; test \"$deviceinfo_flash_kernel_on_update\" = false"]))?;
        Ok(Self {
            base,
            boot,
            recovery,
            running,
        })
    }
    fn power(&self) -> Result<()> {
        let level = read(
            self.base
                .join("sys/class/power_supply/qcom-battery/capacity"),
        )?
        .parse::<u8>()?;
        require((60..=100).contains(&level), "low battery")
    }
    fn root(&self) -> PathBuf {
        self.base.join(&ROOT[1..])
    }
    fn tx(&self, slot: &str) -> PathBuf {
        self.root().join(".ota").join(slot)
    }
    fn modules(&self, rel: &str) -> PathBuf {
        self.base.join("usr/lib/modules").join(rel)
    }
    fn pending(&self, slot: &str, phase: &str) -> Result<()> {
        replace(
            &self.root().join("ota-pending"),
            format!("{slot} {phase}\n").as_bytes(),
            0o644,
        )
    }
    fn clear(&self) -> Result<()> {
        fs::remove_file(self.root().join("ota-pending"))?;
        sync(&self.root())
    }
    fn flash(&self, bytes: &[u8]) -> Result<()> {
        require(
            bytes.len() == SIZE && bytes.starts_with(b"ANDROID!"),
            "boot length",
        )?;
        if fs::read(&self.boot)? == bytes {
            return Ok(());
        }
        self.power()?;
        let mut f = fs::OpenOptions::new().write(true).open(&self.boot)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        require(fs::read(&self.boot)? == bytes, "boot readback")
    }
}
fn save(tx: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    write_file(&tx.join(name), bytes, 0o600)?;
    write_file(
        &tx.join(format!("{name}.sha")),
        hash(bytes).as_bytes(),
        0o600,
    )?;
    require(fs::read(tx.join(name))? == bytes, "backup readback")
}
fn saved(tx: &Path, name: &str) -> Result<Vec<u8>> {
    let bytes = fs::read(tx.join(name))?;
    require(
        hash(&bytes) == read(tx.join(format!("{name}.sha")))?,
        "damaged backup",
    )?;
    Ok(bytes)
}
fn prepare(dev: &Device, tx: &Path, tag: &str, b: &Bundle<'_>) -> Result<()> {
    let work = tx.join("work");
    private(&work)?;
    let stage = tx.join("slot");
    fs::create_dir(&stage)?;
    fs::set_permissions(&stage, fs::Permissions::from_mode(0o755))?;
    for (name, data) in PARTS.into_iter().zip(unpack(b.files[ASSET], tag)?) {
        write_file(&stage.join(name), data, 0o755)?;
    }
    write_file(&stage.join("version"), tag.as_bytes(), 0o644)?;
    write_file(&stage.join("ota-abi"), b.abi.as_bytes(), 0o644)?;
    verify(&stage)?;
    for &name in INPUTS.iter().skip(1) {
        let p = work.join(name);
        write_file(&p, b.files[name], 0o700)?;
        if matches!(name, "clover-session" | "clover-stability") {
            checked(command(p.to_str().ok_or("path")?).arg("--verify"))?;
        } else if name.ends_with(".sh") || name == "autostart" {
            checked(command("/bin/sh").arg("-n").arg(p))?;
        }
    }
    let mods = work.join("lib/modules").join(b.abi);
    for (p, data) in &b.modules {
        let file = mods.join(p);
        fs::create_dir_all(file.parent().unwrap())?;
        write_file(&file, data, 0o644)?;
    }
    let before = fs::read(&dev.boot)?;
    require(
        before.len() == SIZE && before.starts_with(b"ANDROID!"),
        "boot backup",
    )?;
    save(tx, "before.img", &before)?;
    fs::hard_link(tx.join("before.img"), work.join("before.img"))?;
    let recovery = fs::read(&dev.recovery)?;
    require(
        recovery.len() == SIZE && recovery.starts_with(b"ANDROID!"),
        "recovery backup",
    )?;
    save(tx, "recovery.img", &recovery)?;
    drop(recovery);
    checked(command("/usr/bin/python3").current_dir(&work).args([
        "-I",
        "stage.py",
        "--ota",
        &dev.running,
    ]))?;
    let after = fs::read(work.join("after.img"))?;
    require(
        after.len() == SIZE
            && after[..8] == before[..8]
            && after[64..576] == before[64..576]
            && (dev.running == b.abi) == (after == before),
        "local boot mismatch",
    )?;
    write_file(&tx.join("after.sha"), hash(&after).as_bytes(), 0o600)?;
    write_file(&tx.join("running"), dev.running.as_bytes(), 0o600)?;
    let target = dev.modules(b.abi);
    if target.try_exists()? {
        require(
            target.symlink_metadata()?.is_dir() && target.join("modules.dep").is_file(),
            "module index",
        )?;
        for (p, data) in &b.modules {
            require(fs::read(target.join(p))? == *data, "module ABI collision")?;
        }
    } else {
        require(b.abi != dev.running, "running modules")?;
        fs::rename(mods, &target)?;
        sync(target.parent().unwrap())?;
    }
    for (i, (_, dest)) in SERVICES.iter().enumerate() {
        let file = dev.base.join(dest);
        require(file.symlink_metadata()?.is_file(), "service path")?;
        let bytes = fs::read(file)?;
        if *dest == SLEEP && hash(&bytes) != STOCK {
            continue;
        }
        save(tx, &format!("service-{i}"), &bytes)?;
    }
    sync(tx)
}

fn service_mode(dest: &str) -> u32 {
    if dest == SLEEP {
        0o644
    } else {
        0o755
    }
}
fn restore(dev: &Device, slot: &str) -> Result<()> {
    let tx = dev.tx(slot);
    let old = read(tx.join("old"))?;
    require(
        matches!(old.as_str(), "slot-a" | "slot-b") && old != slot,
        "rollback slot",
    )?;
    verify(&dev.root().join(&old))?;
    let running = read(tx.join("running"))?;
    require(
        abi(&running) && dev.modules(&running).join("modules.dep").is_file(),
        "rollback modules",
    )?;
    let before = saved(&tx, "before.img")?;
    let mut files = Vec::new();
    for (i, (_, dest)) in SERVICES.iter().enumerate() {
        let name = format!("service-{i}");
        if *dest == SLEEP && !tx.join(&name).exists() {
            continue;
        }
        files.push((*dest, saved(&tx, &name)?));
    }
    dev.pending(slot, "restore")?;
    dev.flash(&before)?;
    for (dest, data) in files {
        replace(&dev.base.join(dest), &data, service_mode(dest))?;
    }
    let root = dev.root();
    switch(&root, &old)?;
    // A failed activation must not consume the last known rollback slot.
    // Move the rejected payload aside before restoring the previous directory.
    // Both renames can be retried after an interrupted recovery.
    let spare = tx.join("spare");
    if spare.try_exists()? {
        let dest = root.join(slot);
        if dest.try_exists()? {
            fs::rename(&dest, tx.join("rejected"))?;
        }
        fs::rename(spare, dest)?;
        sync(&tx)?;
        sync(&root)?;
    }
    dev.clear()
}
fn activate(
    dev: &Device,
    tag: &str,
    b: &Bundle<'_>,
    checkpoint: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let root = dev.root();
    let (old, slot) = generation(&root, tag)?;
    let tx = dev.tx(slot);
    let stage = tx.join("slot");
    let work = tx.join("work");
    verify(&root.join(old))?;
    write_file(&tx.join("old"), old.as_bytes(), 0o600)?;
    write_file(
        &tx.join("started"),
        read("/proc/sys/kernel/random/boot_id")?.as_bytes(),
        0o600,
    )?;
    let prior = read(root.join(old).join("version"))?;
    write_file(&stage.join("ota-from"), prior.as_bytes(), 0o644)?;
    let after = fs::read(work.join("after.img"))?;
    require(
        hash(&after) == read(tx.join("after.sha"))?
            && saved(&tx, "before.img")? == fs::read(&dev.boot)?,
        "changed boot",
    )?;
    dev.power()?;
    // Independent of the slot symlink, even during a partially completed switch.
    write_file(&tx.join("recover"), &fs::read(env::current_exe()?)?, 0o700)?;
    let hook = format!(
        r#"#!/bin/sh
test -f {ROOT}/ota-pending || exit 0
read -r slot phase < {ROOT}/ota-pending
case "$slot" in
    slot-a|slot-b) "{ROOT}/.ota/$slot/recover" recover </dev/null >/dev/null 2>&1 & ;;
    *) exit 1 ;;
esac
"#
    );
    replace(
        &dev.base.join("etc/local.d/00-clover-ota.start"),
        hook.as_bytes(),
        0o755,
    )?;
    sync(&stage)?;
    sync(&tx)?;
    #[cfg(target_os = "linux")]
    if dev.base == Path::new("/") {
        unsafe { libc::sync() };
    }
    if root.join("ota-reverted").try_exists()? {
        fs::remove_file(root.join("ota-reverted"))?;
    }
    dev.pending(slot, "install")?;
    let result = (|| -> Result<()> {
        let dest = root.join(slot);
        if slot == slots(&root)?.0 {
            for name in PARTS {
                require(
                    fs::read(dest.join(name))? == fs::read(stage.join(name))?,
                    "bootstrap changed",
                )?;
            }
            for name in ["ota-from", "ota-abi"] {
                fs::rename(stage.join(name), dest.join(name))?;
            }
            sync(&dest)?;
        } else {
            if dest.try_exists()? {
                fs::rename(&dest, tx.join("spare"))?;
            }
            fs::rename(stage, dest)?;
        }
        sync(&root)?;
        for (i, (name, dest)) in SERVICES.iter().enumerate() {
            if *dest == SLEEP && !tx.join(format!("service-{i}")).exists() {
                continue;
            }
            require(
                fs::read(dev.base.join(dest))? == saved(&tx, &format!("service-{i}"))?,
                "service changed",
            )?;
            replace(&dev.base.join(dest), b.files[name], service_mode(dest))?;
        }
        dev.flash(&after)?;
        checkpoint()?;
        switch(&root, slot)?;
        dev.pending(slot, "reboot")
    })();
    if result.is_err() {
        restore(dev, slot).map_err(|_| "recovery required")?;
    }
    result
}

// After v1 has bootstrapped the new updater, keep the previous desktop as the
// rollback slot and finish the same release in place. Never replace a running ELF.
fn generation(root: &Path, tag: &str) -> Result<(&'static str, &'static str)> {
    let (active, next) = slots(root)?;
    if installed(root)? == tag
        && previous(root).is_ok()
        && !root.join("current/ota-abi").try_exists()?
    {
        Ok((next, active))
    } else {
        Ok((active, next))
    }
}
fn stage(
    dev: &Device,
    a: &Asset,
    data: &[u8],
    checkpoint: impl FnOnce() -> Result<()>,
) -> Result<()> {
    require(
        a.full && data.len() == a.size && hash(data) == a.sha,
        "release mismatch",
    )?;
    let b = parse(data, &a.tag)?;
    let root = dev.root();
    require(
        !root.join("ota-pending").try_exists()? && version(&a.tag)? >= version(&installed(&root)?)?,
        "pending or downgrade",
    )?;
    dev.power()?;
    private(&root.join(".ota"))?;
    let (_, slot) = generation(&root, &a.tag)?;
    let tx = dev.tx(slot);
    if tx.try_exists()? {
        fs::remove_dir_all(&tx)?;
    }
    private(&tx)?;
    prepare(dev, &tx, &a.tag, &b)?;
    activate(dev, &a.tag, &b, checkpoint)?;
    let _ = fs::remove_dir_all(tx.join("work"));
    Ok(())
}
pub(super) fn candidate(root: &Path, sha: &str) -> Result<()> {
    let cache = root.join(".ota");
    let dir = cache.join("candidate");
    require(
        env::current_exe()? == dir.join("clover-update"),
        "candidate location",
    )?;
    private(&cache)?;
    private(&dir)?;
    for name in ["clover-update", NAME] {
        let st = dir.join(name).symlink_metadata()?;
        require(
            st.is_file()
                && st.uid() == 0
                && st.mode() & 0o077 == 0
                && st.nlink() == 1
                && st.len() <= LIMIT as u64,
            "candidate file",
        )?;
    }
    let data = fs::read(dir.join(NAME))?;
    require(
        hash(&data) == sha && version(VERSION)? > version(&installed(root)?)?,
        "candidate mismatch",
    )?;
    let b = parse(&data, VERSION)?;
    require(
        b.abi == read("/proc/sys/kernel/osrelease")?
            && unpack(b.files[ASSET], VERSION)?.last().copied()
                == Some(fs::read(dir.join("clover-update"))?.as_slice()),
        "candidate kernel or updater mismatch",
    )?;
    let asset = Asset {
        tag: VERSION.into(),
        size: data.len(),
        sha: sha.into(),
        full: true,
        id: None,
    };
    upgrade(root, &asset, &data)
}

pub(super) fn upgrade(root: &Path, a: &Asset, data: &[u8]) -> Result<()> {
    let dev = Device::live()?;
    let free = checked(command("df").args(["-Pk"]).arg(root))?;
    let kb = free
        .lines()
        .last()
        .and_then(|l| l.split_whitespace().nth(3))
        .ok_or("free space")?
        .parse::<u64>()?;
    require(kb >= 1 << 20, "disk space")?;
    stage(&dev, a, data, || Ok(()))
}
pub(super) fn rollback(root: &Path) -> Result<()> {
    let dev = Device::live()?;
    let slot = slots(root)?.0;
    let tx = dev.tx(slot);
    require(
        hash(&fs::read(&dev.boot)?) == read(tx.join("after.sha"))?
            && dev.running == read(root.join("current/ota-abi"))?,
        "unexpected boot",
    )?;
    dev.power()?;
    restore(&dev, slot)
}

fn healthy(dev: &Device, slot: &str) -> Result<bool> {
    let root = dev.root();
    if slots(&root)?.0 != slot
        || dev.running != read(root.join("current/ota-abi"))?
        || hash(&fs::read(&dev.boot)?) != read(dev.tx(slot).join("after.sha"))?
    {
        return Ok(false);
    }
    verify(&root.join(slot))?;
    // Only the first boot. Do not repeatedly wake a tablet after confirmation.
    let mut seen = false;
    for _ in 0..30 {
        let mut labwc = false;
        let mut dock = false;
        for p in fs::read_dir(dev.base.join("proc"))?.flatten() {
            if !p
                .file_name()
                .as_encoded_bytes()
                .iter()
                .all(u8::is_ascii_digit)
            {
                continue;
            }
            if let Ok(exe) = fs::read_link(p.path().join("exe")) {
                labwc |= exe.file_name().is_some_and(|n| n == "labwc");
                dock |= exe == root.join(slot).join("clover-ui")
                    && fs::read(p.path().join("cmdline")).is_ok_and(|args| {
                        args.split(|b| *b == 0).nth(1) == Some(b"dock".as_slice())
                    });
            }
        }
        if labwc && dock && seen {
            return Ok(true);
        }
        seen = labwc && dock;
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    Ok(false)
}
pub(super) fn recover(root: &Path) -> Result<()> {
    let pending = read(root.join("ota-pending"))?;
    let (slot, phase) = pending.split_once(' ').ok_or("journal")?;
    require(
        matches!(slot, "slot-a" | "slot-b") && matches!(phase, "reboot" | "install" | "restore"),
        "journal",
    )?;
    let dev = Device::live()?;
    require(
        env::current_exe()?.canonicalize()? == dev.tx(slot).join("recover"),
        "recovery program",
    )?;
    finish_recovery(&dev, slot, phase, &read("/proc/sys/kernel/random/boot_id")?)
}

fn finish_recovery(dev: &Device, slot: &str, phase: &str, boot_id: &str) -> Result<()> {
    if phase == "reboot" && read(dev.tx(slot).join("started"))? == boot_id {
        return Ok(());
    }
    if phase == "reboot" && healthy(dev, slot).unwrap_or(false) {
        return dev.clear();
    }
    // Never undo an unrelated boot change (e.g. a manual repair in recovery).
    let current = hash(&fs::read(&dev.boot)?);
    let tx = dev.tx(slot);
    require(
        current == read(tx.join("after.sha"))? || current == read(tx.join("before.img.sha"))?,
        "unrecognized boot",
    )?;
    restore(dev, slot)?;
    // Record the reason without dumping any process arguments or device IDs.
    replace(&dev.root().join("ota-reverted"), phase.as_bytes(), 0o644)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_untrusted_paths_and_lengths() {
        for p in [
            "kernel/../../etc/foo.ko.zst",
            "kernel//foo.ko.zst",
            "/kernel/b.ko.zst",
            "kernel/./f.ko.zst",
            "extra/root",
            "modules.dep",
            "kernel/dir/file.ko.zst\0",
        ] {
            assert!(!module(p));
        }
        assert!(module("kernel/net/xt_TCPMSS.ko.zst"));
        for s in [
            "../7.4.0-clover-ipa2-3-1",
            "7.4.0-clover-ipa2--1",
            "7.4.0-clover-ipa2-1-2/",
        ] {
            assert!(!abi(s));
        }
        for v in [&[0u8; 4][..], &[255; 4], &[1, 2]] {
            assert!(take(&mut &v[..]).is_err())
        }
    }
    #[test]
    fn interrupted_and_corrupt_downloads() -> Result<()> {
        let dir = env::temp_dir().join(format!("ota-resume-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let part = dir.join("part");
        let a = Asset {
            tag: VERSION.into(),
            sha: hash(b"abcdef"),
            size: 6,
            full: true,
            id: None,
        };
        fs::write(&part, b"ab")?;
        assert!(resume(&part, &a, |i| {
            assert_eq!(i, 2);
            Ok(true)
        })
        .is_err());
        assert_eq!(
            resume(&part, &a, |i| {
                assert_eq!(i, 2);
                fs::OpenOptions::new()
                    .append(true)
                    .open(&part)?
                    .write_all(b"cdef")?;
                Ok(true)
            })?,
            b"abcdef"
        );
        assert_eq!(resume(&part, &a, |_| panic!())?, b"abcdef");
        fs::write(&part, b"xyz")?;
        assert!(resume(&part, &a, |i| {
            if i == 3 {
                return Ok(false);
            }
            assert_eq!(i, 0);
            fs::write(&part, b"broken")?;
            Ok(true)
        })
        .is_err());
        assert!(!part.exists());
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    #[ignore = "pipe P to the test binary, emulating the settings window"]
    fn pause_download() -> Result<()> {
        let p = env::temp_dir().join(format!("clover-pause-{}", std::process::id()));
        write_file(&p, b"part", 0o600)?;
        let err = transfer(command("/bin/sleep").arg("5"), &p, 8).unwrap_err();
        assert_eq!(err.to_string(), "download paused");
        assert_eq!(fs::read(&p)?, b"part");
        fs::remove_file(p)?;
        Ok(())
    }
    #[test]
    #[ignore = "network check from the tablet, public release only"]
    fn github_resume() -> Result<()> {
        assert_ne!(unsafe { libc::geteuid() }, 0);
        let root = env::current_dir()?.join("network");
        fs::create_dir(&root)?;
        let a = latest()?;
        require(a.tag == "v0.8.3" && !a.full, "fixture changed")?;
        let cache = root.join(".ota");
        private(&cache)?;
        let known = fs::read("in/cloverlte-system-v1.bin")?;
        let url = format!(
            "https://api.github.com/repos/{REPO}/releases/assets/{}",
            a.id.unwrap()
        );
        let out = command("/usr/bin/curl")
            .args([
                "-q",
                "-fsSL",
                "--proto",
                "=https",
                "--max-time",
                "30",
                "--retry",
                "3",
                "--retry-all-errors",
                "-r",
                "0-65535",
                "-H",
                "Accept: application/octet-stream",
                &url,
            ])
            .output()?;
        assert!(
            out.status.success() && out.stdout == known[..65536],
            "range status {:?}, {} bytes",
            out.status.code(),
            out.stdout.len()
        );
        write_file(&cache.join("digest"), a.sha.as_bytes(), 0o600)?;
        write_file(&cache.join("download"), &out.stdout, 0o600)?;
        let inode = cache.join("download").metadata()?.ino();
        assert!(download(&root, &a)? == known);
        assert_eq!(inode, cache.join("download").metadata()?.ino());
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    #[ignore = "read-only check on the installed LTE tablet as root"]
    fn hardware_preflight() -> Result<()> {
        let d = Device::live()?;
        d.power()?;
        require(
            fs::read(&d.boot)?.starts_with(b"ANDROID!")
                && fs::read(&d.recovery)?.starts_with(b"ANDROID!"),
            "header",
        )
    }

    #[test]
    #[ignore = "unprivileged v0.8.2 -> v0.8.3 rehearsal on a disposable Linux tmpfs"]
    fn tablet() -> Result<()> {
        assert_ne!(unsafe { libc::geteuid() }, 0);
        let dir = env::current_dir()?;
        assert!(
            dir.starts_with("/tmp")
                && dir
                    .file_name()
                    .unwrap()
                    .as_encoded_bytes()
                    .starts_with(b"ota090.")
        );
        let src = dir.join("in");
        let package = src.join(NAME);
        if package.exists() {
            fs::remove_file(&package)?;
        }
        let tag = "v0.8.3";
        pack(&src, tag)?;
        let data = fs::read(package)?;
        let a = Asset {
            tag: tag.into(),
            sha: hash(&data),
            size: data.len(),
            full: true,
            id: None,
        };
        let b = parse(&data, tag)?;
        println!("{} bytes, {} module records", data.len(), b.modules.len());
        assert!(parse(&data[..data.len() - 1], tag).is_err());
        let mut bad = data.clone();
        push(&mut bad, REQUIRED[0].as_bytes())?;
        push(&mut bad, b"duplicate")?;
        assert!(parse(&bad, tag).is_err());
        drop(bad);
        let base = dir.join("sandbox");
        fs::create_dir(&base)?;
        let dev = Device {
            boot: base.join("boot"),
            recovery: base.join("recovery"),
            base,
            running: "7.4.0-clover-ipa2-52990724862-1".into(),
        };
        let root = dev.root();
        let seed = |path: &Path, bytes: &[u8]| -> Result<()> {
            fs::create_dir_all(path.parent().unwrap())?;
            write_file(path, bytes, 0o755)
        };
        let old = fs::read(dir.join("old-padded.img"))?;
        seed(&dev.boot, &old)?;
        seed(&dev.recovery, &old)?;
        seed(&dev.modules(&dev.running).join("modules.dep"), b"kept")?;
        seed(&dev.base.join("home/user/private"), b"preserved")?;
        let power = dev
            .base
            .join("sys/class/power_supply/qcom-battery/capacity");
        seed(&power, b"10")?;
        for (_, dest) in SERVICES {
            seed(&dev.base.join(dest), b"previous")?;
        }
        for name in PARTS.into_iter().chain(["version"]) {
            seed(
                &root.join("slot-a").join(name),
                &fs::read(Path::new(ROOT).join("slot-a").join(name))?,
            )?;
        }
        switch(&root, "slot-a")?;
        seed(&root.join("slot-b/old-slot"), b"prior generation")?;
        assert_eq!(installed(&root)?, "v0.8.2");
        assert!(stage(&dev, &a, &data, || panic!()).is_err());
        fs::write(power, b"100")?;
        let mut reached = false;
        let err = stage(&dev, &a, &data, || {
            reached = true;
            Err("simulated switch failure".into())
        })
        .unwrap_err();
        assert!(reached, "{err}");
        let check_old = || -> Result<()> {
            assert_eq!(installed(&root)?, "v0.8.2");
            assert_eq!(hash(&fs::read(&dev.boot)?), hash(&old));
            assert_eq!(hash(&fs::read(&dev.recovery)?), hash(&old));
            for (_, dest) in SERVICES {
                assert_eq!(fs::read(dev.base.join(dest))?, b"previous");
            }
            assert_eq!(read(dev.base.join("home/user/private"))?, "preserved");
            assert!(!root.join("ota-pending").exists());
            Ok(())
        };
        check_old()?;
        assert_eq!(read(root.join("slot-b/old-slot"))?, "prior generation");
        println!("injected failure after boot write restored old generation");
        stage(&dev, &a, &data, || Ok(()))?;
        assert_eq!(installed(&root)?, tag);
        assert_eq!(previous(&root)?, "v0.8.2");
        assert_eq!(read(root.join("ota-pending"))?, "slot-b reboot");
        checked(
            command("/bin/sh")
                .arg("-n")
                .arg(dev.base.join("etc/local.d/00-clover-ota.start")),
        )?;
        assert!(stage(&dev, &a, &data, || panic!()).is_err());
        let expected = fs::read(dir.join("padded.img"))?;
        let image = fs::read(&dev.boot)?;
        let size = u32::from_le_bytes(expected[8..12].try_into()?) as usize;
        assert!(
            image[64..576] == expected[64..576]
                && image[4096..4096 + size] == expected[4096..4096 + size]
        );
        assert_eq!(fs::read(dev.base.join(SLEEP))?, b"previous");
        assert_eq!(
            fs::read(dev.base.join(SERVICES[0].1))?,
            b.files["clover-session"]
        );
        assert!(dev.modules(b.abi).join("modules.dep").is_file());
        println!("installation and pending guard verified");
        finish_recovery(
            &dev,
            "slot-b",
            "reboot",
            &read("/proc/sys/kernel/random/boot_id")?,
        )?;
        assert!(root.join("ota-pending").exists());
        let booted = Device {
            running: b.abi.into(),
            ..dev.clone()
        };
        fs::create_dir_all(dev.base.join("proc/123"))?;
        symlink("/usr/bin/labwc", dev.base.join("proc/123/exe"))?;
        seed(&dev.base.join("proc/456/cmdline"), b"clover-ui\0dock\0")?;
        symlink(root.join("slot-b/clover-ui"), dev.base.join("proc/456/exe"))?;
        finish_recovery(&booted, "slot-b", "reboot", "simulated-next-boot")?;
        assert!(!root.join("ota-pending").exists());
        assert_eq!(installed(&root)?, tag);
        let checksum = dev.tx("slot-b").join("before.img.sha");
        let prior = fs::read(&checksum)?;
        fs::write(&checksum, b"damaged")?;
        assert!(restore(&dev, "slot-b").is_err());
        assert_eq!(installed(&root)?, tag);
        fs::write(&checksum, prior)?;
        restore(&dev, "slot-b")?;
        check_old()?;
        let nested = b.files[ASSET];
        let v1 = Asset {
            tag: tag.into(),
            size: nested.len(),
            full: false,
            id: None,
            sha: hash(nested),
        };
        install(&root, &v1, nested, verify)?;
        stage(&dev, &a, &data, || Ok(()))?;
        assert_eq!(previous(&root)?, "v0.8.2");
        assert_eq!(read(root.join("current/ota-abi"))?, b.abi);
        finish_recovery(&dev, "slot-b", "reboot", "simulated-wrong-kernel")?;
        assert_eq!(read(root.join("ota-reverted"))?, "reboot");
        check_old()?;
        println!("v1 bootstrap and automatic rollback verified");
        let same = Device {
            base: dev.base.clone(),
            boot: dev.boot.clone(),
            recovery: dev.recovery.clone(),
            running: b.abi.to_owned(),
        };
        fs::write(&same.boot, &expected)?;
        let mtime = same.boot.metadata()?.modified()?;
        stage(&same, &a, &data, || Ok(()))?;
        assert_eq!(same.boot.metadata()?.modified()?, mtime);
        finish_recovery(&same, "slot-b", "install", "simulated-interruption")?;
        assert_eq!(read(root.join("ota-reverted"))?, "install");
        assert_eq!(same.boot.metadata()?.modified()?, mtime);
        assert_eq!(hash(&fs::read(&same.boot)?), hash(&expected));
        println!("unchanged ABI skipped both boot writes");
        fs::remove_dir_all(&dev.base)?;
        Ok(())
    }
}
