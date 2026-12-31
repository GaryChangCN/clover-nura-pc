//! QMI IMS Data, service 770 v1. Protocol reference: postmarketOS 81voltd.
//! Only the modem can request its dedicated IPv6 IMS bearer. The host
//! installs neither a default route nor DNS from this bearer.
use crate::qrtr::{frame, invalid, le16, tlv, Addr, Client, Socket, CTRL};
use std::{
    io::{self, Result},
    net::Ipv6Addr,
    os::unix::net::UnixStream,
    thread,
    time::{Duration, Instant},
};

const LOCAL: u8 = 21;
const OK: &[u8] = &[0; 4];
struct Link {
    client: Client,
    handle: [u8; 4],
    peer: Addr,
    connection: [u8; 4],
    sub: [u8; 4],
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.client.request(0x21, &[(1, &self.handle)]).is_err() {
            eprintln!("IMS release unconfirmed")
        }
    }
}
fn profile(p: &[u8]) -> Result<u8> {
    if p.len() != 20
        || p[0] != 3
        || !p[1..4].eq_ignore_ascii_case(b"ims")
        || !matches!(p[8..12], [1 | 2, 0, 0, 0])
        || p[12..16] != 1u32.to_le_bytes()
        || p[17] != 0
        || !(1..=127).contains(&p[16])
    {
        return Err(invalid());
    }
    Ok(p[16])
}
fn id(fields: &[u8], tag: u8) -> Result<[u8; 4]> {
    tlv(fields, tag)?.try_into().map_err(|_| invalid())
}
impl Link {
    fn start(fields: &[u8], peer: Addr) -> Result<Self> {
        let params = tlv(fields, 1)?;
        let index = profile(params)?;
        let connection = id(fields, 16)?;
        let sub = id(fields, 19)?;
        if sub != 1u32.to_le_bytes() {
            return Err(invalid());
        }
        // The modem can ask to reconnect long after the initial LTE attach.
        let home = crate::modem("--nas-get-serving-system")
            .ok()
            .is_some_and(|s| crate::registered(&s).unwrap_or(false));
        if !home {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut client = Client::connect(1)?;
        client.request(0xa2, &[(0x10, &[4, 0, 0, 0, 1, 0, 0, 0]), (0x11, &[2])])?;
        client.request(0x4d, &[(1, &[6])])?;
        let result = client.request(
            0x20,
            &[(0x19, &[6]), (0x31, &[index]), (0x14, &params[1..4])],
        )?;
        let handle = id(&result, 1)?;
        if handle == [255; 4] || handle == [0; 4] {
            return Err(invalid());
        }
        Ok(Self {
            client,
            handle,
            peer,
            connection,
            sub,
        })
    }
    fn address(&mut self) -> Result<Ipv6Addr> {
        for _ in 0..6 {
            let info = self.client.request(0x2d, &[(16, &256u32.to_le_bytes())])?;
            if let Ok(ip) = tlv(&info, 0x25) {
                if let [raw @ .., _] = ip {
                    let addr = Ipv6Addr::from(<[u8; 16]>::try_from(raw).map_err(|_| invalid())?);
                    if !addr.is_unspecified()
                        && !addr.is_unicast_link_local()
                        && !addr.is_multicast()
                    {
                        return Ok(addr);
                    }
                }
            }
            thread::sleep(Duration::from_millis(500));
        }
        Err(io::ErrorKind::AddrNotAvailable.into())
    }
}
fn reply(s: &Socket, to: Addr, kind: u8, txn: u16, cmd: u16, fields: &[(u8, &[u8])]) -> Result<()> {
    let mut pkt = frame(txn, cmd, fields);
    pkt[0] = kind;
    s.send(to, &pkt)
}
fn publish() -> Result<Socket> {
    let socket = Socket::open()?;
    let ctrl = socket.control()?;
    let msg = |op: u32| {
        [op, 770, if op == 10 { 0 } else { 1 }, 0, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<u8>>()
    };
    socket.send(ctrl, &msg(10))?;
    let (from, buf) = socket.recv(Some(Instant::now() + Duration::from_secs(2)))?;
    if from.port != CTRL || buf.len() != 20 || buf[..4] != 4u32.to_le_bytes() || buf[4..] != [0; 16]
    {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    socket.send(ctrl, &msg(4))?;
    Ok(socket)
}
pub fn serve(stop: UnixStream) -> Result<()> {
    let socket = publish()?;
    let mut active: Option<Link> = None;
    let mut seq = 0u16;
    while socket.wait_or_stop(&stop)? {
        let (from, v) = socket.recv(None)?;
        if from.port == CTRL
            || from.node != 0
            || v.len() < 7
            || v[0] != 0
            || le16(&v[5..])? as usize != v.len() - 7
        {
            continue;
        }
        let (tx, cmd) = (le16(&v[1..])?, le16(&v[3..])?);
        let fields = &v[7..];
        let respond = |args: &[(u8, &[u8])]| reply(&socket, from, 2, tx, cmd, args);
        match cmd {
            32 if active.is_none() => match Link::start(fields, from) {
                Ok(mut link) => {
                    respond(&[
                        (2, OK),
                        (16, &[LOCAL]),
                        (17, &link.connection),
                        (18, &link.sub),
                    ])?;
                    seq = seq.wrapping_add(1).max(1);
                    if let Ok(ip) = link.address() {
                        let text = ip.to_string();
                        let mut addr = vec![1, 0, 0, 0, text.len() as u8];
                        addr.extend(text.as_bytes());
                        reply(
                            &socket,
                            from,
                            4,
                            seq,
                            cmd,
                            &[
                                (2, OK),
                                (1, &[LOCAL]),
                                (16, &link.connection),
                                (17, &addr),
                                (18, &link.sub),
                            ],
                        )?;
                        active = Some(link)
                    } else {
                        reply(
                            &socket,
                            from,
                            4,
                            seq,
                            cmd,
                            &[
                                (2, &[0, 0, 13, 0]),
                                (1, &[LOCAL]),
                                (16, &link.connection),
                                (18, &link.sub),
                            ],
                        )?;
                    }
                }
                Err(_) => respond(&[(2, &[1, 0, 52, 0])])?,
            },
            33 if active.as_ref().is_some_and(|a| a.peer.port == from.port)
                && tlv(fields, 1).ok() == Some(&[LOCAL][..])
                && id(fields, 16).is_ok() =>
            {
                active = None;
                respond(&[(2, OK), (16, &[250]), (17, &id(fields, 16)?)])?
            }
            32 | 33 => respond(&[(2, &[1, 0, 48, 0])])?,
            0x23 | 0x2e | 0x34 => respond(&[(2, OK)])?,
            _ => respond(&[(2, &[1, 0, 71, 0])])?,
        }
    }
    Ok(())
}
#[test]
fn ims_only() {
    let mut p = [
        3, 73, 77, 83, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 255, 255,
    ];
    assert_eq!(profile(&p).unwrap(), 2);
    for i in 0..20 {
        assert!(profile(&p[..i]).is_err())
    }
    for i in [0, 1, 8, 12, 16] {
        let old = p[i];
        p[i] = 0;
        assert!(profile(&p).is_err());
        p[i] = old
    }
}
