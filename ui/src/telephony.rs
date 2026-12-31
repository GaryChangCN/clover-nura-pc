//! Single-call QMI VOICE client. Never persist or log remote numbers.
use crate::qrtr::{invalid, le16, tlv, Client};
use std::io::{Error, Result};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: u8,
    pub state: u8,
    pub kind: u8,
    pub direction: u8,
    pub mode: u8,
    pub number: Option<String>,
}
impl Call {
    pub fn incoming(&self) -> bool {
        self.direction == 2 && self.state == 2 && matches!(self.kind, 0 | 2)
    }
    pub fn same(&self, other: &Self) -> bool {
        self.id == other.id
            && self.direction == other.direction
            && self.kind == other.kind
            && self.number == other.number
    }
}
pub fn valid(s: &str) -> bool {
    let digits = s.strip_prefix('+').unwrap_or(s);
    (3..=15).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit())
}
fn number(data: &[u8], id: u8) -> Option<String> {
    let (&n, mut rest) = data.split_first()?;
    for _ in 0..n {
        let [who, pi, len, tail @ ..] = rest else {
            return None;
        };
        let (digits, next) = tail.split_at_checked(*len as usize)?;
        if *who == id {
            let s = std::str::from_utf8(digits).ok()?;
            return (*pi == 0 && valid(s)).then(|| s.to_owned());
        }
        rest = next;
    }
    None
}
fn parse(data: &[u8], ind: bool) -> Result<Vec<Call>> {
    let key = if ind { 1 } else { 0x10 };
    let (&n, calls) = tlv(data, key)?.split_first().ok_or_else(invalid)?;
    if calls.len() != usize::from(n) * 7 {
        return Err(invalid());
    }
    let numbers = tlv(data, if ind { 0x10 } else { 0x11 }).unwrap_or_default();
    Ok(calls
        .chunks_exact(7)
        .filter(|c| c[1] != 9)
        .map(|c| Call {
            id: c[0],
            state: c[1],
            kind: c[2],
            direction: c[3],
            mode: c[4],
            number: number(numbers, c[0]),
        })
        .collect())
}
pub fn list(c: &mut Client) -> Result<Vec<Call>> {
    parse(&c.request(0x2f, &[])?, false)
}
pub fn dial(c: &mut Client, s: &str) -> Result<u8> {
    if !valid(s) || !list(c)?.is_empty() {
        return Err(invalid());
    }
    let reply = c.request(0x20, &[(1, s.as_bytes()), (0x10, &[2])])?;
    match tlv(&reply, 0x10)? {
        [id] => Ok(*id),
        _ => Err(invalid()),
    }
}
pub fn control(c: &mut Client, expected: &Call, answer: bool) -> Result<()> {
    let calls = list(c)?;
    if !calls.iter().any(|x| {
        x.same(expected)
            && (!answer || (x.incoming() && calls.len() == 1))
            && (!expected.incoming() || x.incoming())
    }) {
        return Err(Error::other("通话状态已变化"));
    }
    c.request(if answer { 0x22 } else { 0x21 }, &[(1, &[expected.id])])?;
    Ok(())
}
// Only the Dock subscribes. No timer or repeated modem queries while idle.
pub fn watch(mut notify: impl FnMut() -> bool) -> Result<()> {
    let mut c = Client::connect(9)?;
    c.request(3, &[(0x13, &[1])])?;
    let mut ringing = None;
    let mut calls = list(&mut c)?;
    loop {
        let next = calls.iter().find(|x| x.incoming()).map(|x| x.id);
        if next.is_some() && ringing != next && !notify() {
            return Ok(());
        }
        ringing = next;
        loop {
            let v = if let Some(v) = c.events.pop_front() {
                v
            } else {
                c.read(None)?
            };
            if v[0] == 4 && le16(&v[3..])? == 0x2e {
                calls = parse(&v[7..], true)?;
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validate() {
        for s in ["123", "10000", "+12345678901"] {
            assert!(valid(s))
        }
        for s in ["*123#", "1", "1+23", "12\n", "0011223344556677"] {
            assert!(!valid(s))
        }
    }
    #[test]
    fn indications() {
        let data = [
            1, 8, 0, 1, 7, 2, 2, 2, 4, 0, 0, 16, 7, 0, 1, 7, 0, 3, 49, 50, 51,
        ];
        let c = &parse(&data, true).unwrap()[0];
        assert!(c.incoming());
        assert_eq!(c.number.as_deref(), Some("123"));
        let mut d = data;
        d[16] = 1;
        let restricted = &parse(&d, true).unwrap()[0];
        assert_eq!(restricted.number, None);
        assert!(!c.same(restricted));
        d[5] = 9;
        assert!(parse(&d, true).unwrap().is_empty());
        assert!(parse(&data[..9], true).is_err());
    }
    #[test]
    fn status() {
        assert_eq!(parse(&[16, 1, 0, 0], false).unwrap(), vec![]);
        assert!(parse(&[16, 1, 0, 2], false).is_err());
    }
}
