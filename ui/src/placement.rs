//! SDM660 without CPUFreq can run the "bigger" cluster at a much lower clock.
//! Measure before using this workaround. Never change a clock or a system policy.
use std::{hint::black_box, sync::OnceLock, time::Instant};

const ALL: u64 = 0xff;
const LOW: u64 = 0xe1;
const HIGH: u64 = 0x1e;

fn choose(low: u128, high: u128) -> bool {
    low > 0 && low * 3 < high * 2
}

fn mask() -> Option<u64> {
    let mut set = 0u64;
    // The target has eight cores. A larger kernel mask fails closed with EINVAL.
    let rc = unsafe { libc::sched_getaffinity(0, 8, (&mut set as *mut u64).cast()) };
    (rc == 0).then_some(set)
}
fn apply(set: u64) -> bool {
    // pid 0 addresses only the calling thread.
    unsafe { libc::sched_setaffinity(0, 8, (&set as *const u64).cast()) == 0 }
}

pub struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        apply(ALL);
    }
}
fn measure(set: u64) -> Option<u128> {
    if !apply(set) {
        return None;
    }
    let start = Instant::now();
    let mut x = black_box(12u64);
    for _ in 0..120_000 {
        x = x.wrapping_mul(6364136223846793005).rotate_left(17) ^ x;
    }
    black_box(x);
    Some(start.elapsed().as_nanos())
}
fn probe() -> Option<bool> {
    if std::env::var_os("CLOVER_DEFAULT_SCHEDULING").is_some()
        || std::fs::read("/proc/device-tree/model").ok()? != b"Xiaomi Mi Pad 4 LTE\0"
        || std::fs::read_dir("/sys/devices/system/cpu/cpufreq")
            .ok()?
            .next()
            .is_some()
        || std::fs::read_to_string("/sys/devices/system/cpu/cpu0/topology/cluster_cpus_list")
            .ok()?
            .trim()
            != "0,5-7"
    {
        return None;
    }
    let _restore = Restore;
    let a = measure(LOW)?;
    let b = measure(HIGH)?;
    let d = measure(HIGH)?;
    let c = measure(LOW)?;
    Some(choose(a.min(c), b.min(d)))
}

pub fn during_layout() -> Option<Restore> {
    static PREFER_LOW: OnceLock<bool> = OnceLock::new();
    if mask() == Some(ALL) && *PREFER_LOW.get_or_init(|| probe().unwrap_or(false)) && apply(LOW) {
        Some(Restore)
    } else {
        None
    }
}

#[cfg(test)]
#[test]
fn require_a_clear_inversion() {
    assert!(choose(61, 143));
    assert!(!choose(90, 100));
    assert!(!choose(100, 95));
    assert!(!choose(0, 100));
}
