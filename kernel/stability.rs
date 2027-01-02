// One-shot Clover LTE guard. No event loop, timer, device polling or network.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const ARCHIVE: &str = "var/lib/clover-stability";
const PSTORE: &str = "sys/fs/pstore";
const CPU: &str = "sys/devices/system/cpu";
const SYSCTL: &str = "proc/sys/kernel";
const KEEP: usize = 4;
const MAX_BYTES: u64 = 1024 * 1024;
const CLUSTER: [u8; 4] = [0, 5, 6, 7];

fn read(path: impl AsRef<Path>) -> io::Result<String> {
    Ok(fs::read_to_string(path)?
        .trim_end_matches(['\n', '\0'])
        .into())
}

fn check(ok: bool, msg: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(msg))
    }
}

fn put(path: &Path, value: &str) -> io::Result<()> {
    // Never create a missing kernel knob.
    let mut fd = File::options().write(true).truncate(true).open(path)?;
    fd.write_all(format!("{value}\n").as_bytes())?;
    check(read(path)? == value, "kernel setting did not stick")
}

fn contains(bytes: &[u8], text: &[u8]) -> bool {
    bytes.windows(text.len()).any(|w| w == text)
}

fn evidence(bytes: &[u8]) -> bool {
    [
        b"Kernel panic".as_slice(),
        b"hard LOCKUP",
        b"soft lockup",
        b"Oops:",
        b"rcu_preempt detected",
        b"BUG: unable to handle",
    ]
    .iter()
    .any(|needle| contains(bytes, needle))
}

fn private_dir(dir: &Path) -> io::Result<()> {
    if !dir.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(dir)?;
    }
    let meta = fs::symlink_metadata(dir)?;
    check(
        meta.is_dir()
            && meta.mode() & 0o077 == 0
            && meta.uid() == fs::metadata(dir.parent().unwrap())?.uid(),
        "unsafe crash directory",
    )
}

fn record(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut f = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

fn slot(name: &str) -> bool {
    name.strip_prefix("incident-")
        .is_some_and(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
}

fn incidents(base: &Path) -> io::Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        if slot(&entry.file_name().to_string_lossy()) && entry.file_type()?.is_dir() {
            dirs.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    dirs.sort();
    Ok(dirs.into_iter().map(|(_, path)| path).collect())
}

// Return whether the previous boot already panicked. Never consume or unlink
// pstore records. Skip pmsg and ordinary console logs on clean boots.
fn archive(root: &Path) -> io::Result<bool> {
    let mut records = Vec::new();
    let mut total = 0;
    for entry in fs::read_dir(root.join(PSTORE))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let crash = name.starts_with("dmesg-ramoops-");
        if !(crash || name.starts_with("console-ramoops-")) || !entry.file_type()?.is_file() {
            continue;
        }
        let mut data = vec![];
        File::open(entry.path())?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)?;
        total += data.len() as u64;
        check(
            total <= 2 * MAX_BYTES && data.len() as u64 <= MAX_BYTES,
            "unexpected pstore size",
        )?;
        if crash || evidence(&data) {
            records.push((name, data));
        }
    }
    if records.is_empty() {
        return Ok(false);
    }
    let dir = root.join(ARCHIVE);
    private_dir(&dir)?;
    let name = format!(
        "incident-{}",
        read(root.join("proc/sys/kernel/random/boot_id"))?
    );
    check(slot(&name), "invalid boot ID")?;
    let dest = dir.join(&name);
    let mut old = incidents(&dir)?;
    old.retain(|path| path != &dest);
    // Ramoops dmesg slots can outlive the boot that created them. Do not
    // rotate away the original crash or disarm recovery on later clean boots.
    records.retain(|(file, bytes)| {
        !file.starts_with("dmesg-")
            || !old
                .iter()
                .any(|p| fs::read(p.join(file)).is_ok_and(|b| b == *bytes))
    });
    let panic_seen = records.iter().any(|(_, b)| contains(b, b"Kernel panic"));
    if records.is_empty() {
        return Ok(false);
    }
    if !dest.try_exists()? {
        let tmp = dir.join(format!(".{name}"));
        fs::DirBuilder::new().mode(0o700).create(&tmp)?;
        let result = (|| {
            for (n, bytes) in records {
                record(&tmp.join(n), &bytes)?;
            }
            File::open(&tmp)?.sync_all()?;
            fs::rename(&tmp, &dest)?;
            File::open(&dir)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&tmp);
        }
        result?;
    }
    let excess = old.len().saturating_sub(KEEP - 1);
    for p in old.into_iter().take(excess) {
        fs::remove_dir_all(p)?;
    }
    Ok(panic_seen)
}

fn state(root: &Path, cpu: u8) -> PathBuf {
    root.join(CPU).join(format!("cpu{cpu}/cpuidle/state2"))
}

fn guarded(root: &Path) -> io::Result<Vec<u8>> {
    let mut cpus = CLUSTER.to_vec();
    let policy = root.join(CPU).join("cpufreq/policy1/related_cpus");
    if policy.try_exists()? {
        check(read(policy)? == "1 2 3 4", "unknown performance policy")?;
        cpus.extend(1..=4);
    }
    Ok(cpus)
}
fn qualify(root: &Path) -> io::Result<Vec<u8>> {
    check(
        read(root.join("proc/device-tree/model"))? == "Xiaomi Mi Pad 4 LTE"
            && read(root.join(SYSCTL).join("osrelease"))?.contains("-clover-ipa2-")
            && read(root.join(CPU).join("cpuidle/current_driver"))? == "psci_idle"
            && read(root.join("sys/devices/system/clockevents/broadcast/current_device"))?
                == "arch_mem_timer",
        "unknown platform or idle driver",
    )?;
    let cpus = guarded(root)?;
    for &cpu in &cpus {
        let p = state(root, cpu);
        let (name, desc, cluster) = if CLUSTER.contains(&cpu) {
            ("cpu-sleep-0-1", "pwr-power-collapse", "0,5-7")
        } else {
            ("cpu-sleep-1-1", "perf-power-collapse", "1-4")
        };
        check(
            read(p.join("name"))? == name
                && read(p.join("desc"))? == desc
                && read(
                    root.join(CPU)
                        .join(format!("cpu{cpu}/topology/cluster_cpus_list")),
                )? == cluster,
            "unexpected CPU topology or idle states",
        )?;
    }
    Ok(cpus)
}

fn apply_changes(changes: Vec<(PathBuf, &str, &str)>) -> io::Result<()> {
    let mut done = vec![];
    for (path, old, new) in changes {
        done.push((path.clone(), old));
        if let Err(err) = put(&path, new) {
            for (p, v) in done.into_iter().rev() {
                if let Err(e) = put(&p, v) {
                    eprintln!("rollback {}: {e}", p.display());
                }
            }
            return Err(err);
        }
    }
    Ok(())
}

fn mitigate(root: &Path) -> io::Result<()> {
    let mut changes = vec![];
    for c in qualify(root)? {
        let p = state(root, c).join("disable");
        match read(&p)?.as_str() {
            "0" => changes.push((p, "0", "1")),
            "1" => (),
            _ => return Err(io::Error::other("bad disable flag")),
        }
    }
    apply_changes(changes)
}

fn recover(root: &Path, previous_panic: bool) -> io::Result<()> {
    // Respect disabled detectors, custom reboot delays and explicit tuning.
    // Leave one boot unarmed after a panic to avoid a persistent reboot cycle.
    let sys = root.join(SYSCTL);
    if previous_panic || root.join("etc/clover-no-auto-reboot").try_exists()? {
        println!("watchdog policy unchanged (cooldown or opt-out)");
        return Ok(());
    }
    let trigger = sys.join("hardlockup_panic");
    let delay = sys.join("panic");
    check(
        read(sys.join("watchdog"))? == "1"
            && read(sys.join("nmi_watchdog"))? == "1"
            && read(sys.join("watchdog_thresh"))?
                .parse::<u32>()
                .unwrap_or(0)
                > 0,
        "hard lockup detector inactive",
    )?;
    match read(&trigger)?.as_str() {
        "1" => return Ok(()),
        "0" => (),
        _ => return Err(io::Error::other("invalid hardlockup setting")),
    }
    let mut changes = vec![];
    match read(&delay)?.as_str() {
        "120" => changes.push((delay, "120", "15")),
        value if value.parse::<i32>().unwrap_or(0) > 0 => (),
        _ => return Err(io::Error::other("reboot timer disabled")),
    }
    changes.push((trigger, "0", "1"));
    apply_changes(changes)
}

fn status(root: &Path) -> io::Result<()> {
    for c in guarded(root)? {
        println!(
            "cpu{c} state2 disabled={}",
            read(state(root, c).join("disable"))?
        );
    }
    for key in ["watchdog", "nmi_watchdog", "hardlockup_panic", "panic"] {
        println!("kernel.{key}={}", read(root.join(SYSCTL).join(key))?);
    }
    Ok(())
}

// sleep-inhibitor invokes this once per check. No shell, pgrep, lslocks or grep.
fn locked(locks: &str, dev: u64, inode: u64) -> bool {
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & 0xfffff000);
    let minor = (dev & 255) | ((dev >> 12) & 0xffffff00);
    locks.split_ascii_whitespace().any(|word| {
        let mut fields = word.split(':');
        fields.next().and_then(|v| u64::from_str_radix(v, 16).ok()) == Some(major)
            && fields.next().and_then(|v| u64::from_str_radix(v, 16).ok()) == Some(minor)
            && fields.next().and_then(|v| v.parse().ok()) == Some(inode)
            && fields.next().is_none()
    })
}

fn sleep_busy(root: &Path) -> io::Result<bool> {
    let proc = root.join("proc");
    let lock = fs::metadata(root.join("lib/apk/db/lock"))?;
    if locked(&read(proc.join("locks"))?, lock.dev(), lock.ino()) {
        return Ok(true);
    }
    for entry in fs::read_dir(proc)? {
        let entry = entry?;
        if !entry
            .file_name()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        let path = entry.path();
        let comm = match fs::read(path.join("comm")) {
            Ok(v) => v,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if !comm.starts_with(b"sshd") {
            continue;
        }
        match fs::read(path.join("cmdline")) {
            Ok(cmd) if cmd.starts_with(b"sshd") && cmd.windows(4).any(|s| s == b"pts/") => {
                return Ok(true)
            }
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

fn main() -> io::Result<()> {
    let root = Path::new("/");
    match std::env::args().nth(1).as_deref() {
        Some("--verify") => Ok(()),
        Some("sleep-check") => std::process::exit(if sleep_busy(root).unwrap_or(true) {
            254
        } else {
            0
        }),
        Some("status") => status(root),
        Some("apply") => {
            let last = archive(root);
            mitigate(root)?;
            recover(root, last?)?;
            status(root)
        }
        _ => Err(io::Error::other(
            "usage: clover-stability apply|status|sleep-check",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn write(root: &Path, rel: &str, value: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }
    fn fixture() -> Temp {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "clover-test-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&p).unwrap();
        for (k, v) in [
            ("proc/device-tree/model", "Xiaomi Mi Pad 4 LTE\0"),
            ("proc/sys/kernel/osrelease", "7.4.0-clover-ipa2-123-1"),
            ("sys/devices/system/cpu/cpuidle/current_driver", "psci_idle"),
            (
                "sys/devices/system/clockevents/broadcast/current_device",
                "arch_mem_timer",
            ),
            (
                "proc/sys/kernel/random/boot_id",
                "11111111-2222-3333-4444-555555555555",
            ),
            ("proc/sys/kernel/panic", "120"),
            ("proc/sys/kernel/hardlockup_panic", "0"),
            ("proc/sys/kernel/watchdog", "1"),
            ("proc/sys/kernel/nmi_watchdog", "1"),
            ("proc/sys/kernel/watchdog_thresh", "10"),
            ("sys/fs/pstore/console-ramoops-0", "ordinary boot"),
            ("sys/fs/pstore/pmsg-ramoops-0", "private"),
            ("var/lib/other", "unrelated"),
        ] {
            write(&p, k, v);
        }
        for c in CLUSTER {
            let s = state(&p, c);
            write(&s, "disable", "0");
            write(&s, "name", "cpu-sleep-0-1");
            write(&s, "desc", "pwr-power-collapse");
            write(
                &p,
                &format!("{CPU}/cpu{c}/topology/cluster_cpus_list"),
                "0,5-7",
            );
        }
        Temp(p)
    }
    #[test]
    fn both_clusters_with_osm() {
        let t = fixture();
        let p = &t.0;
        write(p, &format!("{CPU}/cpufreq/policy1/related_cpus"), "1 2 3 4");
        for c in 1..=4 {
            let s = state(p, c);
            write(&s, "name", "cpu-sleep-1-1");
            write(&s, "desc", "perf-power-collapse");
            write(&s, "disable", "0");
            write(&s.parent().unwrap().join("state1"), "disable", "0");
            write(
                p,
                &format!("{CPU}/cpu{c}/topology/cluster_cpus_list"),
                "1-4",
            );
        }
        write(&state(p, 4), "desc", "other");
        assert!(mitigate(p).is_err());
        assert_eq!(read(state(p, 0).join("disable")).unwrap(), "0");
        write(&state(p, 4), "desc", "perf-power-collapse");
        mitigate(p).unwrap();
        for c in 0..8 {
            assert_eq!(read(state(p, c).join("disable")).unwrap(), "1");
        }
        assert_eq!(
            read(state(p, 2).parent().unwrap().join("state1/disable")).unwrap(),
            "0"
        );
    }
    #[test]
    fn only_expected_states() {
        let t = fixture();
        let p = &t.0;
        let other = state(p, 1);
        write(&other, "disable", "0");
        write(
            &state(p, 0).parent().unwrap().join("state1"),
            "disable",
            "0",
        );
        mitigate(p).unwrap();
        mitigate(p).unwrap();
        for c in CLUSTER {
            assert_eq!(read(state(p, c).join("disable")).unwrap(), "1");
        }
        assert_eq!(read(other.join("disable")).unwrap(), "0");
        assert_eq!(
            read(state(p, 0).parent().unwrap().join("state1/disable")).unwrap(),
            "0"
        );
    }
    #[test]
    fn detect_sleep_blockers() {
        assert!(locked(
            "1: POSIX ADVISORY WRITE 1 b3:40:345 0 EOF",
            0xb340,
            345
        ));
        assert!(!locked("b3:40:345", 0xb340, 346));
        assert!(!locked("b3:40:345", 0xb341, 345));
        let t = fixture();
        let p = &t.0;
        write(p, "lib/apk/db/lock", "");
        write(p, "proc/locks", "");
        write(p, "proc/123/comm", "sshd-session");
        write(p, "proc/123/cmdline", "sshd-session: user@notty");
        assert!(!sleep_busy(p).unwrap());
        write(p, "proc/123/cmdline", "sshd-session: user@pts/3");
        assert!(sleep_busy(p).unwrap());
    }
    #[test]
    fn reject_mismatch_before_writing() {
        let t = fixture();
        let p = &t.0;
        write(&state(p, 7), "desc", "other");
        assert!(mitigate(p).is_err());
        assert_eq!(read(state(p, 0).join("disable")).unwrap(), "0");
    }
    #[test]
    fn rollback_on_failed_write() {
        let t = fixture();
        let p = &t.0;
        let first = state(p, 0).join("disable");
        assert!(apply_changes(vec![
            (first.clone(), "0", "1"),
            (p.join("missing"), "0", "1")
        ])
        .is_err());
        assert_eq!(read(first).unwrap(), "0");
        assert!(!p.join("missing").exists());
    }
    #[test]
    fn recovery_is_narrow_and_repeatable() {
        let t = fixture();
        let p = &t.0;
        recover(p, false).unwrap();
        recover(p, false).unwrap();
        for (k, v) in [
            ("hardlockup_panic", "1"),
            ("panic", "15"),
            ("watchdog_thresh", "10"),
        ] {
            assert_eq!(read(p.join(SYSCTL).join(k)).unwrap(), v);
        }
        assert!(!p.join(SYSCTL).join("panic_on_rcu_stall").exists());
    }
    #[test]
    fn honor_opt_out_and_custom_policy() {
        let t = fixture();
        let p = &t.0;
        write(p, "proc/sys/kernel/panic", "0");
        assert!(recover(p, false).is_err());
        write(p, "proc/sys/kernel/panic", "42");
        write(p, "etc/clover-no-auto-reboot", "");
        recover(p, false).unwrap();
        assert_eq!(read(p.join(SYSCTL).join("hardlockup_panic")).unwrap(), "0");
        fs::remove_file(p.join("etc/clover-no-auto-reboot")).unwrap();
        recover(p, false).unwrap();
        assert_eq!(read(p.join(SYSCTL).join("panic")).unwrap(), "42");
    }
    #[test]
    fn private_archive_and_cooldown() {
        let t = fixture();
        let p = &t.0;
        assert!(!archive(p).unwrap());
        assert!(!p.join(ARCHIVE).exists());
        write(
            p,
            "sys/fs/pstore/console-ramoops-0",
            "Kernel panic - not syncing: Hard LOCKUP",
        );
        recover(p, archive(p).unwrap()).unwrap();
        assert_eq!(read(p.join(SYSCTL).join("hardlockup_panic")).unwrap(), "0");
        assert!(archive(p).unwrap());
        let dirs = incidents(&p.join(ARCHIVE)).unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!(
            fs::metadata(dirs[0].join("console-ramoops-0"))
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );
        assert!(!dirs[0].join("pmsg-ramoops-0").exists());
        assert!(p.join(PSTORE).join("console-ramoops-0").exists());
    }
    #[test]
    fn stale_dumps_do_not_rearm_cooldown_or_evict_original() {
        let t = fixture();
        let p = &t.0;
        write(p, "sys/fs/pstore/dmesg-ramoops-0", "Kernel panic");
        assert!(archive(p).unwrap());
        write(
            p,
            "proc/sys/kernel/random/boot_id",
            "11111111-2222-3333-4444-555555555556",
        );
        assert!(!archive(p).unwrap());
        assert_eq!(incidents(&p.join(ARCHIVE)).unwrap().len(), 1);
    }
    #[test]
    fn bounded_and_unrelated_files_preserved() {
        let t = fixture();
        let p = &t.0;
        write(
            p,
            "sys/fs/pstore/console-ramoops-0",
            "Watchdog detected hard LOCKUP on cpu 5",
        );
        private_dir(&p.join(ARCHIVE)).unwrap();
        write(&p.join(ARCHIVE), "other/file", "unrelated");
        for n in 0..7 {
            write(
                p,
                "proc/sys/kernel/random/boot_id",
                &format!("11111111-2222-3333-4444-{n:012}"),
            );
            assert!(!archive(p).unwrap());
        }
        assert_eq!(incidents(&p.join(ARCHIVE)).unwrap().len(), KEEP);
        assert!(p.join(ARCHIVE).join("other/file").exists());
    }
    #[test]
    fn no_follow_archive_link() {
        let t = fixture();
        let p = &t.0;
        write(p, "sys/fs/pstore/console-ramoops-0", "Oops:");
        symlink(p.join("var/lib"), p.join(ARCHIVE)).unwrap();
        assert!(archive(p).is_err());
    }
}
