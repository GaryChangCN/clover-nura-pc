//! 3GPP SMS via QMI WMS. Keep the modem's existing delivery routes.
pub use crate::qrtr::Client;
use crate::qrtr::{invalid, le16, tlv};
use std::io::Result;

// NAS LTE SMS domain, independent of CS voice attachment and WMS readiness.
pub fn transport() -> Result<bool> {
    let res = Client::connect(3)?.request(0x4d, &[])?;
    match tlv(&res, 0x38)? {
        [1, 0, 0, 0] => Ok(true),
        [3, 0, 0, 0] => Ok(false),
        _ => Err(std::io::ErrorKind::NotConnected.into()),
    }
}
// Read the primary subscription's IMS voice service. Registration alone
// does not imply that the tablet can route audio for a phone call.
pub fn voice_registered() -> Result<bool> {
    let mut imsa = Client::connect(0x21)?;
    imsa.request(0x33, &[(0x10, &0u32.to_le_bytes())])?;
    let registration = imsa.request(0x20, &[])?;
    if tlv(&registration, 0x12)? != 2u32.to_le_bytes() {
        return Ok(false);
    }
    let services = imsa.request(0x21, &[])?;
    Ok(tlv(&services, 0x11)? == 2u32.to_le_bytes())
}

// WMS Event Report carries a TPDU and an optional, separate SMSC (0x15).
// Unlike Raw Read, the first byte in the transfer is the TPDU flags.
// Reassemble the length-prefixed SMSC expected by the 3GPP PDU decoder.
fn transfer_pdu(tpdu: &[u8], smsc: Option<&[u8]>) -> Vec<u8> {
    let sc = smsc.unwrap_or_default();
    let mut pdu = Vec::with_capacity(1 + sc.len() + tpdu.len());
    if sc.is_empty() || sc.len() > 255 {
        pdu.push(0);
    } else {
        pdu.push(sc.len() as u8);
        pdu.extend_from_slice(sc);
    }
    pdu.extend_from_slice(tpdu);
    pdu
}
impl Client {
    pub fn open() -> Result<Self> {
        Self::connect(5)
    }
    pub fn subscribe(&mut self) -> Result<()> {
        self.request(1, &[(0x10, &[1])])?;
        Ok(())
    }
    pub fn register_receiver(&mut self) -> Result<()> {
        self.subscribe()?;
        // Transfer-only delivery expects one client to acknowledge each message.
        self.request(0x45, &[(1, &[1])])?;
        Ok(())
    }
    pub fn list(&mut self, storage: u8) -> Result<Vec<u32>> {
        // This modem requires a tag even though the WMS schema marks it optional.
        let mut ids = Vec::new();
        for tag in [0, 1] {
            let res = self.request(0x31, &[(1, &[storage]), (0x11, &[tag]), (0x12, &[1])])?;
            let data = tlv(&res, 1)?;
            let entries = data.get(4..).ok_or_else(invalid)?;
            if entries.len() % 5 != 0
                || entries.len() / 5 != u32::from_le_bytes(data[..4].try_into().unwrap()) as usize
            {
                return Err(invalid());
            }
            ids.extend(
                entries
                    .chunks_exact(5)
                    .filter(|part| part[4] <= 1)
                    .map(|p| u32::from_le_bytes(p[..4].try_into().unwrap())),
            );
        }
        Ok(ids)
    }
    pub fn stored(&mut self, storage: u8, index: u32) -> Result<Vec<u8>> {
        let mut key = vec![storage];
        key.extend(index.to_le_bytes());
        let res = self.request(0x22, &[(1, &key), (0x10, &[1])])?;
        let data = tlv(&res, 1)?;
        if data.len() < 4
            || data[0] > 1
            || data[1] != 6
            || le16(&data[2..])? as usize != data.len() - 4
        {
            return Err(invalid());
        }
        Ok(data[4..].to_vec())
    }
    pub fn receive(
        &mut self,
        mut save: impl FnMut(&[u8]) -> bool,
        mut report: impl FnMut(&'static str),
    ) -> Result<()> {
        loop {
            let v = match self.events.pop_front() {
                Some(v) => v,
                None => self.read(None)?,
            };
            if v[0] != 4 || le16(&v[3..])? != 1 {
                continue;
            }
            if let Ok(d) = tlv(&v[7..], 0x11) {
                if d.len() < 8 || le16(&d[6..])? as usize != d.len() - 8 {
                    report("truncated");
                    continue;
                }
                if d[5] != 6 {
                    report("unsupported");
                    continue;
                }
                let sc = tlv(&v[7..], 0x15).ok();
                let raw = &d[8..];
                let pdu = transfer_pdu(raw, sc);
                // Some firmware returns a complete PDU when there is no
                // separate SMSC. Never retry storage after an I/O error.
                let accepted = if sc.is_none() && crate::pdu::decode(&pdu).is_none() {
                    save(raw)
                } else {
                    save(&pdu)
                };
                if !accepted {
                    report("not-saved");
                    continue;
                }
                report("saved");
                if d[0] == 0 {
                    let mut info = d[1..5].to_vec();
                    info.extend([1, 1]);
                    let mut fields = vec![(1, info.as_slice())];
                    if let Ok(ims) = tlv(&v[7..], 0x16) {
                        if ims == [1] {
                            fields.push((0x12, ims))
                        }
                    }
                    if let Err(err) = self.request(0x37, &fields) {
                        report("ack-failed");
                        return Err(err);
                    }
                    report("acknowledged");
                }
            } else if let Ok([storage, idx @ ..]) = tlv(&v[7..], 0x10) {
                if *storage <= 1 && idx.len() == 4 {
                    if let Ok(pdu) =
                        self.stored(*storage, u32::from_le_bytes(idx.try_into().unwrap()))
                    {
                        save(&pdu);
                    }
                }
            }
        }
    }
    pub fn submit(&mut self, pdu: &[u8], ims: bool) -> Result<()> {
        if pdu.len() > 176 {
            return Err(invalid());
        }
        let mut msg = vec![6];
        msg.extend((pdu.len() as u16).to_le_bytes());
        msg.extend(pdu);
        if ims {
            self.request(0x20, &[(1, &msg), (0x13, &[1])])?;
        } else {
            self.request(0x20, &[(1, &msg)])?;
        }
        Ok(())
    }
}
#[test]
#[ignore = "requires local WMS service"]
fn inbox_probe() {
    let mut c = Client::open().unwrap();
    for k in [0, 1] {
        println!("Storage {k} count {}", c.list(k).unwrap().len());
    }
    c.subscribe().unwrap();
    for (label, id, tag) in [
        ("3GPP ready", 0x5c, 0x11),
        ("primary", 0x57, 0x10),
        ("transport", 0x48, 0x10),
        ("GW domain", 0x40, 1),
        ("LTE domain", 0x51, 0x10),
        ("memory", 0x56, 0x10),
        ("subscription", 0x58, 0x10),
        ("indications", 0x4d, 0x10),
    ] {
        println!(
            "{label} {:?}",
            c.request(id, &[])
                .map(|r| tlv(&r, tag).ok().and_then(|v| v.first().copied()))
        );
    }
    println!("SMSC query {:?}", c.request(0x34, &[]).map(|_| ()));
}

#[test]
#[ignore = "read-only service probes on a QRTR LTE tablet"]
fn telephony_probe() {
    // Check VOICE Get All Call Info without printing any records. A successful
    // command by itself is not evidence of a working call or an audio path.
    let mut nas = Client::connect(3).unwrap();
    println!(
        "LTE SMS domain {:?}",
        nas.request(0x4d, &[])
            .map(|r| tlv(&r, 0x38).ok().and_then(|v| v.first().copied()))
    );
    let mut voice = Client::connect(9).unwrap();
    println!(
        "VOICE status query: {:?}",
        voice.request(0x2f, &[]).map(|_| ())
    );
    let mut imsa = Client::connect(0x21).unwrap();
    println!(
        "IMSA binding {:?}",
        imsa.request(0x34, &[])
            .map(|r| tlv(&r, 0x10).ok().and_then(|v| v.first().copied()))
    );
    println!(
        "IMSA client primary bind {:?}",
        imsa.request(0x33, &[(0x10, &0u32.to_le_bytes())])
            .map(|_| ())
    );
    for (label, id, tag) in [
        ("registration", 0x20, 0x12),
        ("IMS SMS", 0x21, 0x10),
        ("IMS voice", 0x21, 0x11),
    ] {
        println!(
            "{label} {:?}",
            imsa.request(id, &[])
                .map(|r| tlv(&r, tag).ok().and_then(|v| v.first().copied()))
        );
    }
    let mut c = Client::open().unwrap();
    let mut ims = Client::connect(0x12).unwrap();
    println!(
        "IMS client primary bind {:?}",
        ims.request(0x98, &[(1, &0u32.to_le_bytes())]).map(|_| ())
    );
    println!(
        "IMS settings (registration/SMS/voice) {:?}",
        ims.request(0x90, &[])
            .map(|r| [0x19, 0x1b, 0x11]
                .map(|tag| tlv(&r, tag).ok().and_then(|v| v.first().copied())))
    );
    println!(
        "WMS network registration: {:?}",
        c.request(0x4a, &[])
            .and_then(|r| tlv(&r, 0x10)?.first().copied().ok_or_else(invalid))
    );
}

#[test]
fn separate_service_center() {
    let mut tpdu = [
        0x04, 3, 145, 0x21, 0xf3, 0, 8, 0x62, 0x21, 0x13, 0x21, 0x41, 0, 0, 4, 0x4f, 0x60, 0x59,
        0x7d,
    ];
    for first in [0, 4, 0x24] {
        tpdu[0] = first;
        for sc in [None, Some(&[0x91, 0x21, 0xf3][..])] {
            let pdu = transfer_pdu(&tpdu, sc);
            let decoded = crate::pdu::decode(&pdu).unwrap();
            assert_eq!(decoded.body, "你好");
            assert_eq!(decoded.peer, "+123");
        }
    }
}
