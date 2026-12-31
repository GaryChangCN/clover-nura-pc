//! Own only the services started for this labwc login. A stale PipeWire socket
//! cannot tell whether WirePlumber still belongs to the active logind seat.
use std::{
    env, fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::OpenOptionsExt, net::UnixStream, process::CommandExt},
    },
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
unsafe extern "C" {
    fn syscall(number: std::ffi::c_long, ...) -> std::ffi::c_long;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
}

fn observe(pid: u32) -> io::Result<OwnedFd> {
    // __NR_pidfd_open on Linux arm64. musl need not export a wrapper.
    let fd = unsafe { syscall(434, pid as i32, 0u32) as i32 };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // pidfd_open returns an owned descriptor with close-on-exec set.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

#[derive(Debug, PartialEq)]
enum Event {
    Logout,
    Fault,
    Timeout,
}

fn wait(seat: &OwnedFd, service: Option<&OwnedFd>, timeout: i32) -> io::Result<Event> {
    let mut fds = [seat.as_raw_fd(), service.map_or(-1, AsRawFd::as_raw_fd)].map(|fd| PollFd {
        fd,
        events: 1,
        revents: 0,
    });
    loop {
        // Both descriptors remain open while poll sleeps. Logout always wins.
        let rc = unsafe { poll(fds.as_mut_ptr(), fds.len(), timeout) };
        if rc >= 0 {
            return Ok(if fds[0].revents != 0 {
                Event::Logout
            } else if fds[1].revents != 0 {
                Event::Fault
            } else {
                Event::Timeout
            });
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

struct Group(Child);
impl Group {
    fn start(path: &str) -> io::Result<Self> {
        Command::new(path).process_group(0).spawn().map(Self)
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        // Keep the leader unreaped until signalling its private process group.
        // PipeWire's context.exec children share that group. Never use killall.
        unsafe {
            kill(-(self.0.id() as i32), 15);
        }
        let _ = self.0.wait();
    }
}

fn session(seat: &OwnedFd, runtime: PathBuf) -> io::Result<()> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(runtime.join("clover-session.lock"))?;
    // Wait briefly for the previous login's children, never queue supervisors.
    if lock.try_lock().is_err() {
        if wait(seat, None, 750)? == Event::Logout {
            return Ok(());
        }
        lock.try_lock()?;
    }
    if wait(seat, None, 0)? == Event::Logout {
        return Ok(());
    }
    let _wallpaper = Group::start("/usr/local/bin/clover-wallpaper")
        .map_err(|e| eprintln!("wallpaper: {e}"))
        .ok();
    let mut failures = 0;
    loop {
        if UnixStream::connect(runtime.join("pipewire-0")).is_ok() {
            // The user already runs a separate audio server. Leave it alone.
            break;
        }
        let start = Instant::now();
        let audio = Group::start("/usr/bin/pipewire")?;
        let server = observe(audio.0.id())?;
        if wait(seat, Some(&server), -1)? == Event::Logout {
            return Ok(());
        }
        drop(audio);
        if start.elapsed() >= Duration::from_secs(60) {
            failures = 0;
        }
        failures += 1;
        if failures > 2 {
            eprintln!("PipeWire repeatedly exited, automatic restart paused");
            break;
        }
        if wait(seat, None, failures * 1000)? == Event::Logout {
            return Ok(());
        }
    }
    wait(seat, None, -1)?;
    Ok(())
}

fn main() -> io::Result<()> {
    if env::args().nth(1).as_deref() == Some("--verify") {
        return Ok(());
    }
    let id = env::var("LABWC_PID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|p| *p > 1)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let seat = observe(id)?;
    if fs::read_to_string(format!("/proc/{id}/comm"))?.trim() != "labwc" {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    session(&seat, runtime.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_owned_group_is_stopped() {
        let other = Group(
            Command::new("sleep")
                .arg("15")
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let seat = observe(other.0.id()).unwrap();
        let child = Group(
            Command::new("sleep")
                .arg("15")
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let fd = observe(child.0.id()).unwrap();
        assert_eq!(wait(&seat, Some(&fd), 0).unwrap(), Event::Timeout);
        drop(child);
        assert_eq!(wait(&seat, Some(&fd), 1000).unwrap(), Event::Fault);
        assert_eq!(wait(&seat, None, 0).unwrap(), Event::Timeout);
        drop(other);
        assert_eq!(wait(&seat, Some(&fd), 0).unwrap(), Event::Logout);
    }
}
