//! 3GPP TS 23.040 SMS-DELIVER and SMS-SUBMIT. Never log the payload.
#[derive(Debug, PartialEq)]
pub struct Incoming {
    pub peer: String,
    pub body: String,
    pub date: String,
    // UDH concatenation reference, number of parts, part number
    pub part: Option<(u16, u8, u8)>,
}
pub fn number(s: &str) -> Option<String> {
    let n: String = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')'))
        .collect();
    let digits = n.strip_prefix('+').unwrap_or(&n);
    ((1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}
fn bcd(v: u8) -> Option<u8> {
    let (l, h) = (v & 15, v >> 4);
    (l < 10 && h < 10).then_some(l * 10 + h)
}
fn address(raw: &[u8], len: usize, kind: u8) -> Option<String> {
    if kind & 0x70 == 0x50 {
        return gsm(raw, 0, len * 4 / 7);
    }
    let mut s = if kind & 0x70 == 0x10 {
        "+".to_string()
    } else {
        String::new()
    };
    for i in 0..len {
        let n = (raw.get(i / 2)? >> (4 * (i % 2))) & 15;
        s.push(*b"0123456789*#abc".get(n as usize)? as char);
    }
    Some(s)
}
// EF_MSISDN uses an optional alpha tag followed by a fixed 14-byte trailer.
pub fn msisdn(record: &[u8]) -> Option<String> {
    let r = record.get(record.len().checked_sub(14)?..)?;
    let len = r[0] as usize;
    if !(2..=11).contains(&len) || !matches!(r[1] & 0xf0, 0x80 | 0x90 | 0xa0) || r[13] != 0xff {
        return None;
    }
    let bytes = &r[2..1 + len];
    let digits = bytes.len() * 2 - usize::from(bytes.last()? >> 4 == 15);
    if digits < 5 {
        return None;
    }
    number(&address(bytes, digits, r[1])?)
}
#[test]
fn sim_records() {
    let mut record = [0xff; 28];
    assert_eq!(msisdn(&record), None);
    assert_eq!(msisdn(&record[..13]), None);
    record[14..19].copy_from_slice(&[4, 0x91, 0x21, 0x43, 0xf5]);
    assert_eq!(msisdn(&record).as_deref(), Some("+12345"));
    record[15] = 0x81;
    record[18] = 0x65;
    assert_eq!(msisdn(&record[14..]).as_deref(), Some("123456"));
    record[17] = 0xf3;
    assert_eq!(msisdn(&record), None);
}
const ALPHABET:&str="@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞ\u{1b}ÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";
fn gsm(bytes: &[u8], first: usize, end: usize) -> Option<String> {
    if first > end || end * 7 > bytes.len() * 8 {
        return None;
    }
    let mut s = String::new();
    let mut escape = false;
    for i in first..end {
        let j = i * 7 / 8;
        let word = u16::from_le_bytes([bytes[j], bytes.get(j + 1).copied().unwrap_or_default()]);
        let v = ((word >> (i * 7 % 8)) & 127) as u8;
        if escape {
            s.push(match v {
                10 => '\x0c',
                20 => '^',
                40 => '{',
                41 => '}',
                47 => '\\',
                60 => '[',
                61 => '~',
                62 => ']',
                64 => '|',
                101 => '€',
                _ => '�',
            });
            escape = false;
        } else if v == 27 {
            escape = true
        } else {
            s.push(ALPHABET.chars().nth(v as usize)?)
        }
    }
    Some(s)
}
fn header(bytes: &[u8]) -> Option<Option<(u16, u8, u8)>> {
    let mut data = bytes;
    let mut part = None;
    while !data.is_empty() {
        let [kind, len, rest @ ..] = data else {
            return None;
        };
        let (v, next) = rest.split_at_checked(*len as usize)?;
        match (*kind, v) {
            (0, [id, total, no]) => part = Some((*id as u16, *total, *no)),
            (8, [a, b, total, no]) => part = Some((u16::from_be_bytes([*a, *b]), *total, *no)),
            (4 | 5, _) => return None, // Port addressed binary messages are not text
            _ => (),
        }
        data = next
    }
    if part.is_some_and(|(_, total, no)| no == 0 || no > total) {
        return None;
    }
    Some(part)
}
pub fn decode(pdu: &[u8]) -> Option<Incoming> {
    let tp = pdu.get(1 + *pdu.first()? as usize..)?;
    let flags = *tp.first()?;
    if flags & 3 != 0 {
        return None;
    }
    let digits = *tp.get(1)? as usize;
    if !(1..=20).contains(&digits) {
        return None;
    }
    let (addr, rest) = tp.get(3..)?.split_at_checked(digits.div_ceil(2))?;
    let peer = address(addr, digits, tp[2])?;
    let [pid, dcs, yy, mm, dd, h, m, s, _, len, payload @ ..] = rest else {
        return None;
    };
    if *pid == 0x40 {
        return None;
    }
    let date = format!(
        "20{:02}-{:02}-{:02} {:02}:{:02}:{:02}",
        bcd(*yy)?,
        bcd(*mm)?,
        bcd(*dd)?,
        bcd(*h)?,
        bcd(*m)?,
        bcd(*s)?
    );
    let (skip, part) = if flags & 64 != 0 {
        let size = 1 + *payload.first()? as usize;
        (size, header(payload.get(1..size)?)?)
    } else {
        (0, None)
    };
    let len = *len as usize;
    let body = match *dcs {
        0x00..=0x1f if dcs & 12 == 0 => gsm(payload, (skip * 8).div_ceil(7), len)?,
        0xd0..=0xdf | 0xf0..=0xf3 => gsm(payload, (skip * 8).div_ceil(7), len)?,
        0x08..=0x0b | 0x18..=0x1b | 0xe0..=0xef => {
            let bytes = payload.get(skip..len)?;
            if bytes.len() % 2 != 0 {
                return None;
            }
            String::from_utf16_lossy(
                &bytes
                    .chunks_exact(2)
                    .map(|a| u16::from_be_bytes([a[0], a[1]]))
                    .collect::<Vec<_>>(),
            )
        }
        _ => return None,
    };
    Some(Incoming {
        peer,
        body: body.replace('\0', "�"),
        date,
        part,
    })
}
// A single UCS-2 message. No implicit multipart billing or automatic retries.
pub fn submit(to: &str, text: &str) -> Option<Vec<u8>> {
    let n = number(to)?;
    let digits = n.trim_start_matches('+').as_bytes();
    let body: Vec<_> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    if text.trim().is_empty() || body.len() > 140 {
        return None;
    }
    let mut pdu = vec![
        0,
        1,
        0,
        digits.len() as u8,
        if n.starts_with('+') { 145 } else { 129 },
    ];
    for pair in digits.chunks(2) {
        pdu.push((pair[0] - 48) | ((pair.get(1).map_or(15, |d| d - 48)) << 4));
    }
    pdu.extend([0, 8, body.len() as u8]);
    pdu.extend(body);
    Some(pdu)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn submit_chinese() {
        assert_eq!(
            submit("+123", "你好").unwrap(),
            [0, 1, 0, 3, 145, 0x21, 0xf3, 0, 8, 4, 0x4f, 0x60, 0x59, 0x7d]
        );
        for bad in ["", "++12", "*123#", "1;2", "123\n"] {
            assert!(submit(bad, "Hi").is_none())
        }
        assert!(submit("100", "").is_none());
        assert!(submit("100", &"中".repeat(71)).is_none());
    }
    #[test]
    fn receive() {
        assert_eq!(ALPHABET.chars().count(), 128);
        let mut p = vec![
            0, 0, 3, 145, 0x21, 0xf3, 0, 0, 0x62, 0x21, 0x13, 0x21, 0x41, 0, 0, 5, 0xe8, 0x32,
            0x9b, 0xfd, 6,
        ];
        let msg = decode(&p).unwrap();
        assert_eq!(msg.body, "hello");
        assert_eq!(msg.peer, "+123");
        p[1] = 64;
        p[7] = 8;
        p.truncate(15);
        p.extend([10, 5, 0, 3, 12, 2, 1, 0x4f, 0x60, 0x59, 0x7d]);
        let msg = decode(&p).unwrap();
        assert_eq!(msg.body, "你好");
        assert_eq!(msg.part, Some((12, 2, 1)));
        for i in 0..p.len() {
            assert!(decode(&p[..i]).is_none())
        }
    }
}
