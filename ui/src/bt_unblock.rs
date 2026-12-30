//! OpenRC calls this once, before hci_uart registers the Bluetooth controller.
use std::{
    env,
    fs::OpenOptions,
    io::{self, Write},
};

// Linux rfkill_event v1: native u32 index (ignored for CHANGE_ALL), type,
// operation, soft, hard. Do not change the state of Wi-Fi or the modem.
const BLUETOOTH: u8 = 2;
const CHANGE_ALL: u8 = 3;
const EVENT: [u8; 8] = [0, 0, 0, 0, BLUETOOTH, CHANGE_ALL, 0, 0];

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (Some("--verify"), None) => Ok(()),
        (Some("--unblock"), None) => {
            let mut rf = OpenOptions::new().write(true).open("/dev/rfkill")?;
            if rf.write(&EVENT)? != EVENT.len() {
                return Err(io::Error::from(io::ErrorKind::WriteZero));
            }
            Ok(())
        }
        _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
    }
}

#[test]
fn matches_previous_rfkill_packet() {
    assert_eq!(&EVENT, b"\x00\x00\x00\x00\x02\x03\x00\x00")
}
