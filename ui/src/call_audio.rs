//! Keep both Q6Voice DPCM endpoints active for the lifetime of a call.
//! Audio travels between the DSP and the modem. No captured samples enter this process.
use std::{
    ffi::{c_char, c_void, CString},
    io::{Error, Result},
    process::Command,
};
type Handle = *mut c_void;
#[link(name = "asound")]
extern "C" {
    fn snd_pcm_open(out: *mut Handle, name: *const c_char, stream: i32, mode: i32) -> i32;
    fn snd_pcm_set_params(
        pcm: Handle,
        format: i32,
        access: i32,
        channels: u32,
        rate: u32,
        resample: i32,
        latency: u32,
    ) -> i32;
    fn snd_pcm_start(pcm: Handle) -> i32;
    fn snd_pcm_forward(pcm: Handle, frames: usize) -> isize;
    fn snd_pcm_close(pcm: Handle) -> i32;
}
fn device(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (addr, title) = line.split_once(':')?;
        let (card, id) = addr.split_once('-')?;
        if card != "00"
            || !title.trim_start().starts_with("CS-Voice ")
            || !title.contains("playback 1")
            || !title.contains("capture 1")
        {
            return None;
        }
        Some(format!("hw:0,{}", id.parse::<u8>().ok()?))
    })
}
fn pcm() -> Option<String> {
    device(&std::fs::read_to_string("/proc/asound/pcm").ok()?)
}
pub fn available() -> bool {
    unavailable_reason().is_none()
}
// Having a duplex PCM says nothing about modem firmware stability. A
// development opt-in must be renewed locally after every boot.
pub fn unavailable_reason() -> Option<&'static str> {
    use std::os::unix::fs::MetadataExt;
    if pcm().is_none() {
        return Some("当前内核没有通话音频，无法拨打或接听。");
    }
    if !std::fs::symlink_metadata("/run/clover-voice-trial")
        .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0)
    {
        return Some("通话测试曾导致基带重启，拨打和接听已停用。");
    }
    None
}
fn mixer(key: &str, value: Option<&str>) -> Result<String> {
    let mut cmd = Command::new("/usr/sbin/amixer");
    cmd.env("LC_ALL", "C").args([
        "-c",
        "0",
        if value.is_some() { "cset" } else { "cget" },
        &format!("name={key}"),
    ]);
    if let Some(v) = value {
        cmd.arg(v);
    }
    let out = cmd.output()?;
    if out.status.success() {
        if let Some(s) = String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|s| s.trim().strip_prefix(": values="))
        {
            return Ok(s.to_owned());
        }
    }
    Err(Error::other(format!("mixer {key}")))
}
fn check(step: &str, rc: i32) -> Result<()> {
    if rc < 0 {
        Err(Error::other(format!("PCM {step} {rc}")))
    } else {
        Ok(())
    }
}
#[derive(Default)]
pub struct Bridge {
    streams: Vec<Handle>,
    saved: Vec<(&'static str, String)>,
}
impl Bridge {
    pub fn open() -> Result<Self> {
        if let Some(reason) = unavailable_reason() {
            return Err(Error::other(reason));
        }
        let name = CString::new(pcm().ok_or_else(|| Error::other("内核未提供通话音频"))?).unwrap();
        let mut bridge = Self::default();
        for (k, v) in [
            ("Digital CIC1 MUX", "0"),
            ("Digital DEC1 MUX", "1"),
            ("PRI_MI2S_RX Voice Mixer CS-Voice", "on"),
            ("CS-Voice Capture Mixer LPI_MI2S_TX_3", "on"),
        ] {
            let old = mixer(k, None)?;
            if old != v {
                bridge.saved.push((k, old));
                if mixer(k, Some(v))? != v {
                    return Err(Error::other(format!("route {k}")));
                }
            }
        }
        for stream in 0..=1 {
            let mut p = std::ptr::null_mut();
            // ALSA non-blocking open, S16_LE, RW_INTERLEAVED, mono.
            unsafe {
                check("open", snd_pcm_open(&mut p, name.as_ptr(), stream, 1))?;
                bridge.streams.push(p);
                check("params", snd_pcm_set_params(p, 2, 3, 1, 8000, 0, 512000))?;
                // The dummy FE carries no speech. ALSA rejects START on an
                // empty playback ring with EPIPE, so advance the virtual pointer.
                if stream == 0 {
                    let n = snd_pcm_forward(p, 1024);
                    if n <= 0 {
                        return Err(Error::other(format!("PCM prime {n}")));
                    }
                }
                check(
                    if stream == 0 { "playback" } else { "capture" },
                    snd_pcm_start(p),
                )?;
            }
        }
        Ok(bridge)
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        for p in self.streams.drain(..).rev() {
            unsafe {
                snd_pcm_close(p);
            }
        }
        for (k, v) in self.saved.drain(..).rev() {
            let _ = mixer(k, Some(&v));
        }
    }
}
#[test]
fn duplex_only() {
    assert_eq!(
        device("00-02: CS-Voice (*) :  : playback 1 : capture 1").as_deref(),
        Some("hw:0,2")
    );
    assert!(device("00-00: MultiMedia1 (*) :  : playback 1 : capture 1").is_none());
    assert!(device("00-02: CS-Voice (*) : playback 1").is_none());
}
