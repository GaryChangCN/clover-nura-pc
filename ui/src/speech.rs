//! One utterance, one explicitly selected service. Never log a request or a reply.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::hmac;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    net::{TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};
use tungstenite::{protocol::WebSocketConfig, Message};

pub const RATE: usize = 16000;
pub const MAX_BYTES: usize = RATE * 2 * 30;
const NET: &str = "连接失败，请检查网络和系统时间";
const BAD: &str = "服务拒绝请求，请检查密钥、权限和额度";
const EMPTY: &str = "没听清，请重试";
const INVALID: &str = "请检查语音输入设置";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Service {
    pub id: String,
    pub key: String,
    pub option: String,
    pub secret: String,
}
impl Service {
    pub fn from_config(config: &Value) -> Result<Self> {
        let id = config["provider"].as_str().ok_or(INVALID)?;
        let field = |name: &str| config[id][name].as_str().unwrap_or("").trim().to_owned();
        let s = Self {
            id: id.into(),
            key: field("key"),
            option: field("option"),
            secret: field("secret"),
        };
        let token = |t: &str| {
            !t.is_empty()
                && t.len() <= 512
                && t.bytes()
                    .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
        };
        if !token(&s.key) || s.option.is_empty() || s.option.len() > 64 {
            return Err(INVALID);
        }
        let valid = match id {
            "azure" => {
                !s.option.starts_with('-')
                    && !s.option.ends_with('-')
                    && s.option
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            }
            "openai" => s
                .option
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c)),
            "xfyun" => token(&s.secret) && s.option.bytes().all(|c| c.is_ascii_alphanumeric()),
            _ => false,
        };
        if !valid {
            return Err(INVALID);
        }
        Ok(s)
    }
    pub fn recognize(&self, pcm: &[u8], cancel: &AtomicBool) -> Result<String> {
        if pcm.len() < 6400
            || pcm.len() > MAX_BYTES
            || pcm.len() % 2 != 0
            || !pcm
                .chunks_exact(2)
                .any(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs() > 32)
        {
            return Err(EMPTY);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消");
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let text = if self.id == "xfyun" {
            self.dictate(pcm, cancel)?
        } else {
            self.post(pcm)?
        };
        clean(&text)
    }
    fn post(&self, pcm: &[u8]) -> Result<String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(35)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into();
        let wav = wave(pcm);
        let mut r = if self.id == "azure" {
            let host = format!("{}.cognitiveservices.azure.com", self.option);
            let path = "/stt/speech/recognition/conversation/cognitiveservices/v1";
            agent
                .post(format!("https://{host}{path}?language=zh-CN&format=simple"))
                .header("Ocp-Apim-Subscription-Key", &self.key)
                .header(
                    "Content-Type",
                    "audio/wav; codecs=audio/pcm; samplerate=16000",
                )
                .send(wav)
        } else {
            let boundary = "clover-audio-0e31b6dd4a";
            let body = multipart(boundary, &self.option, &wav);
            agent
                .post("https://api.openai.com/v1/audio/transcriptions")
                .header("Authorization", format!("Bearer {}", self.key))
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .send(body)
        }
        .map_err(|_| NET)?;
        if !r.status().is_success() {
            return Err(BAD);
        }
        let bytes = r
            .body_mut()
            .with_config()
            .limit(128 * 1024)
            .read_to_vec()
            .map_err(|_| NET)?;
        self.parse_http(&bytes)
    }
    fn parse_http(&self, bytes: &[u8]) -> Result<String> {
        let data: Value = serde_json::from_slice(bytes).map_err(|_| BAD)?;
        let key = if self.id == "azure" {
            if data["RecognitionStatus"] != "Success" {
                return Err(EMPTY);
            }
            "DisplayText"
        } else {
            "text"
        };
        Ok(data[key].as_str().ok_or(EMPTY)?.to_owned())
    }
    #[cfg(test)]
    pub(crate) fn check_test_signature(&self) {
        let expected=B64.encode(r#"api_key="sample", algorithm="hmac-sha256", headers="host date request-line", signature="dYKCPvBP8QmRLRErElPfuUIVNwq9CjnZFMZUKiyb8DA=""#);
        assert!(self
            .signed("Wed, 30 Dec 2026 11:00:00 GMT")
            .contains(&format!("authorization={}&", encode(&expected))));
    }
    fn signed(&self, date: &str) -> String {
        let raw = format!("host: {HOST}\ndate: {date}\nGET /v2/iat HTTP/1.1");
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes());
        let sig = B64.encode(hmac::sign(&key, raw.as_bytes()));
        let auth = B64.encode(format!(
            r#"api_key="{}", algorithm="hmac-sha256", headers="host date request-line", signature="{sig}""#,
            self.key
        ));
        format!(
            "wss://{HOST}/v2/iat?authorization={}&date={}&host={HOST}",
            encode(&auth),
            encode(date)
        )
    }
    fn dictate(&self, pcm: &[u8], cancel: &AtomicBool) -> Result<String> {
        let timeout = Duration::from_secs(8);
        let tcp = (HOST, 443)
            .to_socket_addrs()
            .map_err(|_| NET)?
            .take(3)
            .find_map(|a| TcpStream::connect_timeout(&a, timeout).ok())
            .ok_or(NET)?;
        tcp.set_read_timeout(Some(timeout)).map_err(|_| NET)?;
        tcp.set_write_timeout(Some(timeout)).map_err(|_| NET)?;
        let cfg = WebSocketConfig::default()
            .max_message_size(Some(128 * 1024))
            .max_frame_size(Some(128 * 1024));
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消");
        }
        let url = self.signed(&httpdate::fmt_http_date(SystemTime::now()));
        let (mut ws, _) =
            tungstenite::client_tls_with_config(url, tcp, Some(cfg), None).map_err(|_| NET)?;
        let mut parts = BTreeMap::new();
        let deadline = Instant::now() + Duration::from_secs(48);
        let mut frames = pcm.chunks(1280);
        let mut first = true;
        let mut ended = false;
        while Instant::now() < deadline {
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消");
            }
            let sent = Instant::now();
            if !ended {
                let bytes = frames.next().unwrap_or_default();
                ended = bytes.is_empty();
                let status = if first {
                    0
                } else if ended {
                    2
                } else {
                    1
                };
                let mut payload = json!({"data":{"status":status,"format":"audio/L16;rate=16000","encoding":"raw","audio":B64.encode(bytes)}});
                if first {
                    payload["common"] = json!({"app_id":self.option});
                    payload["business"] = json!({"language":"zh_cn","accent":"mandarin","domain":"iat","dwa":"wpgs","vad_eos":10000});
                    first = false;
                }
                ws.send(Message::text(payload.to_string()))
                    .map_err(|_| NET)?;
            }
            if let tungstenite::stream::MaybeTlsStream::Rustls(tls) = ws.get_mut() {
                tls.sock
                    .set_read_timeout(Some(if ended {
                        timeout
                    } else {
                        Duration::from_millis(4)
                    }))
                    .map_err(|_| NET)?;
            }
            match ws.read() {
                Ok(Message::Text(raw)) => {
                    let v: Value = serde_json::from_str(&raw).map_err(|_| BAD)?;
                    if update(&mut parts, &v)? {
                        return Ok(parts.into_values().collect());
                    }
                }
                Ok(Message::Close(_)) => return Err(NET),
                Ok(_) => (),
                Err(tungstenite::Error::Io(e))
                    if !ended
                        && matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                {
                    ()
                }
                Err(_) => return Err(NET),
            }
            if !ended {
                std::thread::sleep(Duration::from_millis(40).saturating_sub(sent.elapsed()))
            }
        }
        Err(NET)
    }
}

const HOST: &str = "iat-api.xfyun.cn";
fn encode(s: &str) -> String {
    s.bytes()
        .map(|c| {
            if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
                (c as char).to_string()
            } else {
                format!("%{c:02X}")
            }
        })
        .collect()
}
fn update(parts: &mut BTreeMap<u64, String>, v: &Value) -> Result<bool> {
    if v["code"] != 0 {
        return Err(BAD);
    }
    let r = &v["data"]["result"];
    if !r.is_null() {
        if r["pgs"] == "rpl" {
            let lo = r["rg"][0].as_u64().ok_or(BAD)?;
            let hi = r["rg"][1].as_u64().ok_or(BAD)?;
            parts.retain(|i, _| *i < lo || *i > hi);
        }
        let words = r["ws"]
            .as_array()
            .ok_or(BAD)?
            .iter()
            .filter_map(|w| w["cw"][0]["w"].as_str())
            .collect();
        parts.insert(r["sn"].as_u64().ok_or(BAD)?, words);
        if parts.values().map(String::len).sum::<usize>() > 16384 || parts.len() > 1024 {
            return Err(BAD);
        }
    }
    Ok(v["data"]["status"] == 2)
}
// Only printable, single-line text may enter a focused app (including terminals).
fn clean(s: &str) -> Result<String> {
    let text = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(EMPTY);
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || text.chars().count() > 2048
    {
        return Err(BAD);
    }
    Ok(text)
}
fn wave(pcm: &[u8]) -> Vec<u8> {
    let mut data =
        b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\0\0\0"
            .to_vec();
    let n = pcm.len() as u32;
    data[4..8].copy_from_slice(&(n + 36).to_le_bytes());
    data[40..44].copy_from_slice(&n.to_le_bytes());
    data.extend_from_slice(pcm);
    data
}
fn multipart(boundary: &str, model: &str, wav: &[u8]) -> Vec<u8> {
    let mut body=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\nContent-Type: audio/wav\r\n\r\n").into_bytes();
    body.extend_from_slice(wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn per_service_credentials_and_endpoint() {
        let mut data = json!({"provider":"azure","azure":{"option":"sample-speech","key":"test"}});
        assert!(Service::from_config(&data).is_ok());
        for invalid in ["other.example", "name/path", "key@other", "", "-start"] {
            data["azure"]["option"] = json!(invalid);
            assert!(Service::from_config(&data).is_err());
        }
        data["provider"] = json!("openai");
        assert!(Service::from_config(&data).is_err());
        data["openai"] = json!({"option":"gpt-transcribe","key":"test\r\nExtra: x"});
        assert!(Service::from_config(&data).is_err());
    }
    #[test]
    fn pcm_wav_and_multipart() {
        let data = wave(&[1, 2, 3, 4]);
        assert_eq!(data.len(), 48);
        assert_eq!(&data[4..8], &40u32.to_le_bytes());
        assert_eq!(&data[24..28], &16000u32.to_le_bytes());
        assert_eq!(&data[28..32], &32000u32.to_le_bytes());
        assert_eq!(&data[40..44], &4u32.to_le_bytes());
        let body = multipart("boundary", "gpt-transcribe", &data);
        assert!(body.windows(data.len()).any(|w| w == data));
        assert!(body.ends_with(b"\r\n--boundary--\r\n"));
        assert!(body.starts_with(b"--boundary\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\ngpt-transcribe\r\n"));
    }
    #[test]
    fn correction_replaces_prior_segments_in_order() {
        let mut parts = BTreeMap::new();
        for (sn, word) in [(2, "号"), (1, "你")] {
            assert!(!update(
                &mut parts,
                &json!({"code":0,"data":{"result":{"sn":sn,"ws":[{"cw":[{"w":word}]}]},"status":1}})
            )
            .unwrap());
        }
        assert!(update(&mut parts,&json!({"code":0,"data":{"result":{"sn":3,"pgs":"rpl","rg":[2,2],"ws":[{"cw":[{"w":"好"},{"w":"号"}]}]},"status":2}})).unwrap());
        assert_eq!(parts.into_values().collect::<String>(), "你好");
    }
    #[test]
    fn rejects_silence_or_canceled_before_network() {
        let cfg = json!({"provider":"xfyun","xfyun":{"option":"sample","key":"sample","secret":"sample"}});
        let s = Service::from_config(&cfg).unwrap();
        assert_eq!(s.recognize(&[0; 8000], &AtomicBool::new(false)), Err(EMPTY));
        assert_eq!(
            s.recognize(&[9; 8000], &AtomicBool::new(true)),
            Err("已取消")
        );
        assert!(s
            .signed("Wed, 30 Dec 2026 11:00:00 GMT")
            .contains("date=Wed%2C%2030%20Dec%202026%2011%3A00%3A00%20GMT&host=iat-api.xfyun.cn"));
    }
    #[test]
    fn xfyun_matches_extension_with_synthetic_credentials() {
        let service=Service::from_config(&json!({"provider":"xfyun","xfyun":{"option":"sample","key":"sample","secret":"sample"}})).unwrap();
        // Reference vector generated independently with the extension's Web Crypto code.
        service.check_test_signature();
    }
    #[test]
    fn parses_only_the_selected_http_service() {
        let mut s = Service::from_config(
            &json!({"provider":"azure","azure":{"option":"example","key":"test"}}),
        )
        .unwrap();
        let success = r#"{"RecognitionStatus":"Success","DisplayText":"测试。"}"#;
        assert_eq!(s.parse_http(success.as_bytes()).unwrap(), "测试。");
        assert_eq!(
            s.parse_http(br#"{"RecognitionStatus":"NoMatch"}"#),
            Err(EMPTY)
        );
        s.id = "openai".into();
        assert_eq!(s.parse_http(br#"{"text":"hello"}"#).unwrap(), "hello");
        assert!(s.parse_http(success.as_bytes()).is_err());
    }
    #[test]
    fn text_never_sends_enter_or_control_sequences() {
        assert_eq!(clean("你\n好\r\n USB\t测试"), Ok("你 好 USB 测试".into()));
        assert!(clean("\u{1b}[A").is_err());
        assert!(clean(" \n").is_err());
        assert!(clean("x\u{202e}abc").is_err());
    }
}
