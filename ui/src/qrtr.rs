//! Linux QRTR transport for QMI services on Clover modem node 0.
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    time::{Duration, Instant},
};
const FAMILY: u16 = 42; // AF_QIPCRTR
pub(crate) const CTRL: u32 = 0xffff_fffe;

type Result<T> = io::Result<T>;
pub(crate) fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn timeout() -> io::Error {
    io::ErrorKind::TimedOut.into()
}
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub(crate) struct Addr {
    family: u16,
    pad: u16,
    pub(crate) node: u32,
    pub(crate) port: u32,
}
impl Addr {
    pub(crate) fn new(node: u32, port: u32) -> Self {
        Self {
            family: FAMILY,
            pad: 0,
            node,
            port,
        }
    }
    const LEN: libc::socklen_t = std::mem::size_of::<Self>() as _;
}
pub(crate) struct Socket(OwnedFd);
impl Socket {
    pub(crate) fn open() -> Result<Self> {
        let fd = unsafe { libc::socket(FAMILY as _, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }
    pub(crate) fn send(&self, to: Addr, data: &[u8]) -> Result<()> {
        let n = unsafe {
            libc::sendto(
                self.0.as_raw_fd(),
                data.as_ptr().cast(),
                data.len(),
                0,
                (&to as *const Addr).cast(),
                Addr::LEN,
            )
        };
        if n != data.len() as isize {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[allow(dead_code)] // Only clover-lte serves requests.
    pub(crate) fn wait_or_stop(&self, stop: &std::os::unix::net::UnixStream) -> Result<bool> {
        let item = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = [item(self.0.as_raw_fd()), item(stop.as_raw_fd())];
        loop {
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } >= 0 {
                return Ok(fds[1].revents == 0);
            }
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        }
    }
    pub(crate) fn recv(&self, end: Option<Instant>) -> Result<(Addr, Vec<u8>)> {
        let mut addr = Addr::default();
        let mut len = Addr::LEN;
        let mut poll = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            let ms = match end {
                Some(t) => {
                    let d = t.saturating_duration_since(Instant::now());
                    if d.is_zero() {
                        return Err(timeout());
                    }
                    d.as_millis() as i32
                }
                None => -1,
            };
            let rc = unsafe { libc::poll(&mut poll, 1, ms) };
            if rc == 0 {
                return Err(timeout());
            }
            if rc < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            break;
        }
        let mut buf = vec![0u8; 8192];
        let n = unsafe {
            libc::recvfrom(
                poll.fd,
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
                (&mut addr as *mut Addr).cast(),
                &mut len,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        if len != Addr::LEN || addr.family != FAMILY {
            return Err(invalid());
        }
        buf.truncate(n as usize);
        Ok((addr, buf))
    }
    pub(crate) fn control(&self) -> Result<Addr> {
        let mut local = Addr::default();
        let mut len = Addr::LEN;
        if unsafe {
            libc::getsockname(
                self.0.as_raw_fd(),
                (&mut local as *mut Addr).cast(),
                &mut len,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Addr::new(local.node, CTRL))
    }
    fn service(&self, id: u32) -> Result<Addr> {
        self.send(
            self.control()?,
            &[10u32, id, 0, 0, 0]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        )?;
        let end = Instant::now() + Duration::from_secs(4);
        loop {
            let (from, buf) = self.recv(Some(end))?;
            if from.port != CTRL || buf.len() < 20 {
                continue;
            }
            let n = |i: usize| u32::from_le_bytes(buf[i..i + 4].try_into().unwrap());
            if n(0) == 4 && n(4) == id && n(12) == 0 && n(16) != 0 {
                return Ok(Addr::new(0, n(16)));
            }
        }
    }
}
pub(crate) fn le16(data: &[u8]) -> Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(..2).ok_or_else(invalid)?.try_into().unwrap(),
    ))
}
pub(crate) fn tlv(mut data: &[u8], key: u8) -> Result<&[u8]> {
    while let [k, lo, hi, rest @ ..] = data {
        let len = u16::from_le_bytes([*lo, *hi]) as usize;
        let (v, next) = rest.split_at_checked(len).ok_or_else(invalid)?;
        if *k == key {
            return Ok(v);
        }
        data = next;
    }
    Err(invalid())
}
pub(crate) fn frame(tx: u16, cmd: u16, fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut buf = vec![0];
    buf.extend(tx.to_le_bytes());
    buf.extend(cmd.to_le_bytes());
    buf.extend([0, 0]);
    for &(id, v) in fields {
        buf.push(id);
        buf.extend((v.len() as u16).to_le_bytes());
        buf.extend(v)
    }
    let len = (buf.len() - 7) as u16;
    buf[5..7].copy_from_slice(&len.to_le_bytes());
    buf
}
pub struct Client {
    service: u32,
    socket: Socket,
    addr: Addr,
    tx: u16,
    pub(crate) events: VecDeque<Vec<u8>>,
}
impl Client {
    pub fn connect(id: u32) -> Result<Self> {
        let socket = Socket::open()?;
        let addr = socket.service(id)?;
        Ok(Self {
            socket,
            addr,
            service: id,
            tx: 0,
            events: VecDeque::new(),
        })
    }
    pub(crate) fn read(&self, end: Option<Instant>) -> Result<Vec<u8>> {
        loop {
            let (from, data) = self.socket.recv(end)?;
            if from.port == CTRL {
                if data.starts_with(&5u32.to_le_bytes())
                    && data.get(4..8) == Some(self.service.to_le_bytes().as_slice())
                {
                    return Err(io::ErrorKind::NotConnected.into());
                }
                continue;
            }
            if from.node == self.addr.node
                && from.port == self.addr.port
                && data.len() >= 7
                && le16(&data[5..])? as usize == data.len() - 7
            {
                return Ok(data);
            }
        }
    }
    pub(crate) fn request(&mut self, cmd: u16, fields: &[(u8, &[u8])]) -> Result<Vec<u8>> {
        self.tx = self.tx.wrapping_add(1).max(1);
        self.socket.send(self.addr, &frame(self.tx, cmd, fields))?;
        let end = Instant::now()
            + Duration::from_secs(if self.service == 5 && cmd == 0x20 {
                65
            } else if self.service == 1 && cmd == 0x20 {
                15
            } else {
                6
            });
        loop {
            let v = self.read(Some(end))?;
            if v[0] == 4
                && self.events.len() < 128
                && (le16(&v[3..])? == 1 || (self.service == 9 && le16(&v[3..])? == 0x2e))
            {
                self.events.push_back(v);
                continue;
            }
            if v[0] != 2 || le16(&v[1..])? != self.tx || le16(&v[3..])? != cmd {
                continue;
            }
            let result = tlv(&v[7..], 2)?;
            if le16(result)? != 0 {
                return Err(io::Error::other(format!("QMI {}", le16(&result[2..])?)));
            }
            return Ok(v[7..].to_vec());
        }
    }
}
#[test]
fn framing() {
    let b = frame(17, 1, &[(0x10, &[1])]);
    assert_eq!(b, [0, 17, 0, 1, 0, 4, 0, 16, 1, 0, 1]);
    assert_eq!(tlv(&b[7..], 16).unwrap(), [1]);
    assert!(tlv(&[2, 3, 0, 0], 2).is_err());
}
