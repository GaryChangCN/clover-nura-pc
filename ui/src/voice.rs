//! Non-focusing dictation strip, owned by the existing Dock.
use super::*;
use serde_json::{json, Value};
use speech::{Service, MAX_BYTES};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use wayland::{Control, Request};

const PROVIDERS: [&str; 3] = ["xfyun", "azure", "openai"];
fn load() -> Value {
    serde_json::from_str(&read(config("voice.json")))
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
// Never serialize credentials, even when reading a pre-release configuration.
fn metadata(data: &Value) -> Value {
    let mut out = json!({"enabled":data["enabled"]==true,"provider":data["provider"]});
    for id in PROVIDERS {
        if data[id]["record"].is_string() {
            let row = &data[id];
            out[id] = json!({"record":row["record"],"option":row["option"],"persistent":row["persistent"]==true,"vault":row["vault"]==true,"auto":automatic(row)});
        }
    }
    out
}
const LOCKED: &str = "密钥环不可用或会话已结束，请解锁或重新填写密钥";
type Reply<T> = Result<T, &'static str>;

// Pipe secrets directly to libsecret. The session collection works on auto-login
// without prompting for the password of the persistent login keyring.
async fn keyring(op: &str, id: &str, row: &Value, input: Option<&Value>) -> Reply<Value> {
    let record = row["record"].as_str().ok_or(LOCKED)?;
    let mut args = vec!["/usr/bin/timeout", "45", "/usr/bin/secret-tool", op];
    if op == "store" {
        args.push("--label=Clover 语音输入");
        if row["persistent"] == true {
            args.push("--collection=/org/freedesktop/secrets/collection/login");
        } else {
            args.push("--collection=/org/freedesktop/secrets/collection/session");
        }
    }
    args.extend([
        "application",
        "org.clover.Voice",
        "provider",
        id,
        "record",
        record,
    ]);
    let flags = gio::SubprocessFlags::STDIN_PIPE
        | gio::SubprocessFlags::STDOUT_PIPE
        | gio::SubprocessFlags::STDERR_PIPE;
    let launcher = gio::SubprocessLauncher::new(flags);
    if row["vault"] == true {
        let auto = automatic(row);
        if auto {
            ensure_auto(op == "store").await?;
        }
        if !vault_dir(auto).join("bus").exists() {
            return Err("请先解锁语音密钥环");
        }
        vault_env(&launcher, auto);
    }
    let proc = launcher
        .spawn(
            &args
                .into_iter()
                .map(std::ffi::OsStr::new)
                .collect::<Vec<_>>(),
        )
        .map_err(|_| LOCKED)?;
    let data = glib::Bytes::from_owned(input.map(|v| v.to_string()).unwrap_or_default());
    let (out, err) = proc
        .communicate_future(Some(&data))
        .await
        .map_err(|_| LOCKED)?;
    if !proc.is_successful() {
        // A session item may already have disappeared on logout.
        if op == "clear"
            && proc.has_exited()
            && proc.exit_status() == 1
            && err.is_none_or(|b| b.is_empty())
        {
            return Ok(Value::Null);
        }
        return Err(LOCKED);
    }
    if op == "lookup" {
        return serde_json::from_slice(&out.ok_or(LOCKED)?).map_err(|_| LOCKED);
    }
    Ok(Value::Null)
}
pub async fn verify_selected() -> bool {
    selected(&load()).await.is_ok()
}
async fn selected(cfg: &Value) -> Reply<Service> {
    let id = cfg["provider"]
        .as_str()
        .filter(|id| PROVIDERS.contains(id))
        .ok_or(LOCKED)?;
    let mut data = cfg.clone();
    data[id] = keyring("lookup", id, &cfg[id], None).await?;
    if data[id]["option"] != cfg[id]["option"] {
        return Err(LOCKED);
    }
    Service::from_config(&data)
}
#[derive(Clone, Copy, PartialEq)]
enum Storage {
    Session,
    Manual,
    Auto,
}

async fn update(id: &str, credentials: Option<Value>, storage: Storage) -> Reply<&'static str> {
    let persistent = storage != Storage::Session;
    let mut cfg = load();
    let old = cfg[id].clone();
    let Some(mut creds) = credentials else {
        keyring("clear", id, &old, None).await?;
        cfg[id] = Value::Null;
        if cfg["provider"] == id {
            cfg["provider"] = Value::Null;
        }
        return store(&cfg).then_some("已清除").ok_or("无法更新语音设置");
    };
    if creds["key"] == "" && creds["secret"] == "" && old["record"].is_string() {
        let previous = keyring("lookup", id, &old, None).await?;
        if id != "openai" && previous["option"] != creds["option"] {
            return Err("更换资源时请重新填写密钥");
        }
        creds["key"] = previous["key"].clone();
        creds["secret"] = previous["secret"].clone();
    }
    cfg["provider"] = json!(id);
    cfg[id] = creds.clone();
    Service::from_config(&cfg)?;
    cfg[id] = json!({"option":creds["option"],"record":glib::uuid_string_random().as_str(),"persistent":persistent,"vault":persistent,"auto":storage==Storage::Auto});
    keyring("store", id, &cfg[id], Some(&creds)).await?;
    if keyring("lookup", id, &cfg[id], None).await.as_ref() != Ok(&creds) {
        let _ = keyring("clear", id, &cfg[id], None).await;
        return Err("密钥环读回失败，已保留原设置");
    }
    if !store(&cfg) {
        let _ = keyring("clear", id, &cfg[id], None).await;
        return Err("无法保存语音设置");
    }
    if old["record"].is_string() && keyring("clear", id, &old, None).await.is_err() {
        return Ok("已保存，旧密钥仍需在系统密钥环中删除");
    }
    Ok("已保存并选用此服务")
}
// A separate login collection keeps TinyDM's PAM keyring untouched. The bus
// belongs to this login only. Never save the user's passphrase for auto-login.
fn automatic(row: &Value) -> bool {
    row["persistent"] == true && row["vault"] == true && row["auto"] == true
}
fn vault_data(auto: bool) -> std::path::PathBuf {
    glib::user_data_dir().join(if auto {
        "clover/voice-auto-keyring"
    } else {
        "clover/voice-keyring"
    })
}
fn vault_dir(auto: bool) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").hash(&mut hash);
    let name = if auto {
        "clover-auto-vault"
    } else {
        "clover-vault"
    };
    glib::user_runtime_dir().join(format!("{name}-{:x}", hash.finish()))
}
fn vault_env(launcher: &gio::SubprocessLauncher, auto: bool) {
    let dir = vault_dir(auto);
    launcher.setenv("XDG_RUNTIME_DIR", &dir, true);
    launcher.setenv("XDG_DATA_HOME", vault_data(auto), true);
    launcher.setenv(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={}/bus", dir.display()),
        true,
    );
    launcher.unsetenv("GNOME_KEYRING_CONTROL");
}
// This random secret opens ONLY a separate voice collection. Never cache a
// user's password, unlock the desktop login keyring, or promote session keys.
fn auto_secret(path: &std::path::Path, create: bool) -> std::io::Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    use std::{
        fs,
        io::{Read, Write},
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    };
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let dir = path.parent().ok_or_else(invalid)?;
    if create {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let uid = unsafe { libc::geteuid() };
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
        return Err(invalid());
    }
    if create && !path.try_exists()? {
        let mut bytes = [0u8; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| invalid())?;
        let value = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(value.as_bytes())?;
        file.sync_all()?;
        fs::File::open(dir)?.sync_all()?;
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.uid() != uid || m.mode() & 0o077 != 0 || m.nlink() != 1 {
        return Err(invalid());
    }
    let mut value = String::new();
    f.take(65).read_to_string(&mut value)?;
    if value.len() != 64 || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(value)
}
async fn ensure_auto(create: bool) -> Reply<()> {
    use std::os::unix::fs::DirBuilderExt;
    let runtime = vault_dir(true);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&runtime)
        .map_err(|_| LOCKED)?;
    let lock = std::fs::File::open(&runtime).map_err(|_| LOCKED)?;
    for _ in 0..100 {
        if lock.try_lock().is_ok() {
            if runtime.join("ready").is_file() && runtime.join("bus").exists() {
                return Ok(());
            }
            let data = vault_data(true).join("keyrings/login.keyring");
            let path = glib::home_dir().join(".local/state/clover-voice/unlock");
            if !create && !data.is_file() {
                return Err(LOCKED);
            }
            let secret = auto_secret(&path, create && !data.exists()).map_err(|_| LOCKED)?;
            unlock(secret, true).await?;
            std::fs::write(runtime.join("ready"), b"").map_err(|_| LOCKED)?;
            return Ok(());
        }
        glib::timeout_future(Duration::from_millis(100)).await;
    }
    Err(LOCKED)
}
pub fn startup() {
    let cfg = load();
    if PROVIDERS.iter().any(|&id| automatic(&cfg[id])) {
        spawn(async {
            if ensure_auto(false).await.is_err() {
                eprintln!("无法自动解锁语音密钥环");
            }
        })
    }
}
pub async fn enable_auto() -> Reply<()> {
    let cfg = load();
    let id = cfg["provider"]
        .as_str()
        .filter(|s| PROVIDERS.contains(s))
        .ok_or(LOCKED)?;
    if cfg[id]["persistent"] != true || cfg[id]["vault"] != true {
        return Err("仅可迁移已长期保存的语音密钥");
    }
    if !automatic(&cfg[id]) {
        let creds = keyring("lookup", id, &cfg[id], None).await?;
        update(id, Some(creds), Storage::Auto).await?;
    }
    selected(&load()).await.map(|_| ())
}
async fn unlock(password: String, auto: bool) -> Reply<()> {
    use std::os::unix::fs::DirBuilderExt;
    if password.is_empty() {
        return Err("请输入密钥环密码");
    }
    let dir = vault_dir(auto);
    for path in [&dir, &vault_data(auto)] {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
            .map_err(|_| LOCKED)?;
    }
    let flags = gio::SubprocessFlags::STDIN_PIPE
        | gio::SubprocessFlags::STDOUT_PIPE
        | gio::SubprocessFlags::STDERR_SILENCE;
    let launcher = gio::SubprocessLauncher::new(flags);
    vault_env(&launcher, auto);
    let run = |cmd: &[&str], data: String| {
        let child = launcher.spawn(&cmd.iter().map(std::ffi::OsStr::new).collect::<Vec<_>>());
        async move {
            let child = child.map_err(|_| LOCKED)?;
            let (result, _) = child
                .communicate_future(Some(&glib::Bytes::from_owned(data.into_bytes())))
                .await
                .map_err(|_| LOCKED)?;
            if !child.is_successful() {
                return Err(LOCKED);
            }
            Ok(result.unwrap_or_else(|| glib::Bytes::from_static(b"")))
        }
    };
    if !dir.join("bus").exists() {
        run(
            &[
                "/usr/bin/dbus-daemon",
                "--session",
                "--fork",
                &format!("--address=unix:path={}/bus", dir.display()),
            ],
            String::new(),
        )
        .await?;
    }
    run(
        &[
            "/usr/bin/timeout",
            "10",
            "/usr/bin/gnome-keyring-daemon",
            "--unlock",
            "--components=secrets",
        ],
        password,
    )
    .await?;
    run(
        &[
            "/usr/bin/timeout",
            "10",
            "/usr/bin/gnome-keyring-daemon",
            "--start",
            "--components=secrets",
        ],
        String::new(),
    )
    .await?;
    let reply = run(
        &[
            "/usr/bin/gdbus",
            "call",
            "--session",
            "--dest",
            "org.freedesktop.secrets",
            "--object-path",
            "/org/freedesktop/secrets/collection/login",
            "--method",
            "org.freedesktop.DBus.Properties.Get",
            "org.freedesktop.Secret.Collection",
            "Locked",
        ],
        String::new(),
    )
    .await?;
    if reply.as_ref() == b"(<false>,)\n" {
        Ok(())
    } else {
        Err("密钥环尚未解锁，请检查密码")
    }
}
fn unlock_dialog(s: Rc<settings::Settings>) {
    let dialog = settings::dialog(&s.win, "解锁语音密钥环");
    let help =
        label("请输入语音密钥环密码。首次使用时将用此密码创建密钥环。此密码只用于手动解锁。");
    help.set_wrap(true);
    help.set_max_width_chars(26);
    dialog.content_area().append(&help);
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some("密钥环密码"));
    dialog.content_area().append(&password);
    dialog
        .add_button("解锁或创建", gtk::ResponseType::Ok)
        .add_css_class("primary");
    spawn(async move {
        let ok = dialog.run_future().await == gtk::ResponseType::Ok;
        dialog.close();
        if ok {
            let value = password.text().to_string();
            password.set_text("");
            s.lock(true);
            let result = unlock(value, false).await;
            s.lock(false);
            s.message(result.err().unwrap_or("语音密钥环已解锁"));
        }
    });
}
fn change(
    s: Rc<settings::Settings>,
    id: &'static str,
    credentials: Option<Value>,
    storage: Storage,
) {
    s.lock(true);
    s.message("正在访问系统密钥环…");
    spawn(async move {
        let result = update(id, credentials, storage).await;
        s.lock(false);
        match result {
            Ok(msg) => {
                launch_ui(&["voice-reload"]);
                s.open("voice");
                s.message(msg)
            }
            Err(msg) => s.message(msg),
        }
    });
}
#[test]
fn auto_secret_is_private_and_never_replaced() {
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    let dir = std::env::temp_dir().join(format!("voice-test-{}", glib::uuid_string_random()));
    let path = dir.join("key");
    assert!(auto_secret(&path, false).is_err());
    let key = auto_secret(&path, true).unwrap();
    assert!(key == auto_secret(&path, false).unwrap());
    assert!(key == auto_secret(&path, true).unwrap());
    symlink(&path, dir.join("symlink")).unwrap();
    assert!(auto_secret(&dir.join("symlink"), false).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(auto_secret(&path, true).is_err());
    assert!(!automatic(
        &json!({"vault":true,"auto":true,"persistent":false})
    ));
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn config_never_contains_keys() {
    let cfg = json!({"floating":false,"enabled":true,"provider":"azure","azure":{"option":"demo","record":"id","key":"sensitive","secret":"sensitive"},"xfyun":{"key":"sensitive"}});
    let file = metadata(&cfg);
    assert!(!file.to_string().contains("sensitive"));
    assert!(file.get("floating").is_none());
    assert_eq!(file["azure"]["record"], "id");
    assert!(file["xfyun"].is_null());
}
fn store(data: &Value) -> bool {
    let dest = config("voice.json");
    if std::fs::create_dir_all(dest.parent().unwrap()).is_err() {
        return false;
    }
    gio::File::for_path(dest)
        .replace_contents(
            metadata(data).to_string().as_bytes(),
            None,
            false,
            gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
            gio::Cancellable::NONE,
        )
        .is_ok()
}
fn save(s: &settings::Settings, data: &Value) -> bool {
    if !store(data) {
        s.message("无法保存语音设置");
        return false;
    }
    launch_ui(&["voice-reload"]);
    s.message("已保存");
    true
}
pub fn page(s: &Rc<settings::Settings>, root: &gtk::Box) {
    root.append(&settings::heading("键盘与语音"));
    let cfg = load();
    let general = settings::group();
    root.append(&general);
    let row = settings::setting(
        "input-keyboard-symbolic",
        "屏幕键盘",
        "也可按 Super+K 显示或收起",
    );
    let show = button("切换键盘", || launch_ui(&["keyboard"]));
    show.add_css_class("light");
    row.append(&show);
    settings::add_row(&general, &row);
    keyboard::preference(s, &general);
    let row = settings::setting(
        "audio-input-microphone-symbolic",
        "语音输入",
        "在任务栏显示麦克风。隐藏任务栏时，操控中心变为浮标",
    );
    let toggle = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(cfg["enabled"] == true)
        .build();
    row.append(&toggle);
    settings::add_row(&general, &row);
    let weak = Rc::downgrade(s);
    toggle.connect_state_set(move |_, on| {
        let mut cfg = load();
        cfg["enabled"] = json!(on);
        if weak.upgrade().is_some_and(|s| save(&s, &cfg)) {
            glib::Propagation::Proceed
        } else {
            glib::Propagation::Stop
        }
    });
    root.append(&settings::section("语音识别"));
    let general = settings::group();
    root.append(&general);
    let row = settings::setting(
        "network-server-symbolic",
        "识别服务",
        "停止或满 30 秒上传，可能计费",
    );
    let select = gtk::DropDown::from_strings(&["讯飞听写", "Azure Speech", "OpenAI"]);
    let active = PROVIDERS
        .iter()
        .position(|&id| cfg["provider"] == id)
        .unwrap_or(0);
    select.set_selected(active as u32);
    row.append(&select);
    settings::add_row(&general, &row);
    let fields = v(10);
    root.append(&fields);
    provider_fields(s, &fields, active);
    let weak = Rc::downgrade(s);
    select.connect_selected_notify(move |dd| {
        if let Some(s) = weak.upgrade() {
            let i = dd.selected() as usize;
            if i < PROVIDERS.len() {
                s.message("点「保存并使用」后切换服务");
                provider_fields(&s, &fields, i)
            }
        }
    });
}
fn provider_fields(s: &Rc<settings::Settings>, root: &gtk::Box, i: usize) {
    clear(root);
    let id = PROVIDERS[i];
    let option = gtk::Entry::new();
    let (title, hint) = match id {
        "azure" => ("资源名称", "仅填资源名，不含域名"),
        "openai" => ("转写模型", "gpt-transcribe"),
        _ => ("APPID", "语音听写（流式版）"),
    };
    option.set_placeholder_text(Some(hint));
    let saved = load();
    option.set_text(saved[id]["option"].as_str().unwrap_or(if id == "openai" {
        "gpt-transcribe"
    } else {
        ""
    }));
    let key = gtk::PasswordEntry::new();
    let secret = gtk::PasswordEntry::new();
    let stored = saved[id]["record"].is_string();
    for input in [&key, &secret] {
        input.set_show_peek_icon(true);
        input.set_placeholder_text(Some(if stored {
            "留空保留原密钥"
        } else {
            "请输入密钥"
        }));
    }
    let credentials = settings::group();
    root.append(&credentials);
    let inputs = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
    for field in [
        option.upcast_ref::<gtk::Widget>(),
        key.upcast_ref(),
        secret.upcast_ref(),
    ] {
        inputs.add_widget(field);
    }
    let line = settings::row(title, "");
    option.set_width_chars(22);
    line.append(&option);
    settings::add_row(&credentials, &line);
    let line = settings::row("API Key", "");
    line.append(&key);
    settings::add_row(&credentials, &line);
    if id == "xfyun" {
        let line = settings::row("API Secret", "");
        line.append(&secret);
        settings::add_row(&credentials, &line);
    }
    let persist = gtk::CheckButton::with_label("长期保存在语音密钥环");
    persist.set_active(saved[id]["persistent"] == true);
    let storage = h(8);
    persist.set_hexpand(true);
    storage.append(&persist);
    let weak = Rc::downgrade(s);
    let unlock = button("解锁密钥环", move || {
        if let Some(s) = weak.upgrade() {
            unlock_dialog(s)
        }
    });
    unlock.add_css_class("light");
    storage.append(&unlock);
    root.append(&storage);
    let auto = gtk::CheckButton::with_label("登录后自动解锁此服务");
    auto.set_active(automatic(&saved[id]));
    auto.set_sensitive(persist.is_active());
    let target = auto.downgrade();
    persist.connect_toggled(move |b| {
        if let Some(t) = target.upgrade() {
            t.set_sensitive(b.is_active());
            if !b.is_active() {
                t.set_active(false)
            }
        }
    });
    root.append(&auto);
    let hint = label("默认仅本次登录有效。自动解锁会在本机保存随机密钥，能访问此账户或完整备份的人也能使用凭据。改为手动保存前请先解锁。");
    hint.add_css_class("muted");
    hint.set_wrap(true);
    root.append(&hint);
    let actions = h(8);
    let weak = Rc::downgrade(s);
    let erase = button("清除此服务密钥", move || {
        if let Some(s) = weak.upgrade() {
            spawn(async move {
                if settings::confirm(
                    &s.win,
                    "清除语音密钥",
                    "清除后需重新填写此服务的密钥，其他服务不受影响。",
                )
                .await
                {
                    change(s, id, None, Storage::Session)
                }
            })
        }
    });
    erase.set_sensitive(stored);
    let weak = Rc::downgrade(s);
    let apply = button("保存并使用", move || {
        let Some(s) = weak.upgrade() else { return };
        let credentials = json!({"option":option.text().trim(),"key":key.text().trim(),"secret":secret.text().trim()});
        change(
            s,
            id,
            Some(credentials),
            if !persist.is_active() {
                Storage::Session
            } else if auto.is_active() {
                Storage::Auto
            } else {
                Storage::Manual
            },
        )
    });
    apply.add_css_class("primary");
    erase.add_css_class("danger");
    actions.append(&apply);
    actions.append(&erase);
    root.append(&actions);
}

#[derive(Default)]
pub struct Voice(RefCell<Option<Rc<Strip>>>);
impl Voice {
    pub fn refresh(
        &self,
        app: &gtk::Application,
        ctl: Control,
        dock: &gtk::Box,
        visible: Option<shelf::Preferences>,
        keyboard: &gtk::Button,
        mouse: &gtk::ToggleButton,
    ) {
        let cfg = load();
        let mut current = self.0.borrow_mut();
        let strip = current.get_or_insert_with(|| Strip::new(app, ctl, mouse, keyboard));
        strip.place(dock, visible);
        strip.reset();
        strip.mic.set_visible(cfg["enabled"] == true);
    }
    pub fn place(&self, dock: &gtk::Box, visible: Option<shelf::Preferences>) {
        if let Some(strip) = self.0.borrow().as_ref() {
            strip.place(dock, visible);
        }
    }
    pub fn cancel(&self) {
        if let Some(strip) = self.0.borrow().as_ref() {
            strip.reset()
        }
    }
}

#[derive(Clone, Copy)]
struct Position {
    x: f64,
    y: f64,
    folded: bool,
}
impl Position {
    fn load() -> Self {
        let p: Value =
            serde_json::from_str(&read(config("voice-position.json"))).unwrap_or_default();
        Self {
            x: p["x"].as_f64().unwrap_or(0.).clamp(0., 1.),
            y: p["y"].as_f64().unwrap_or(0.88).clamp(0., 1.),
            folded: p["folded"] == true,
        }
    }
    fn save(self) {
        let data = json!({"x":self.x,"y":self.y,"folded":self.folded}).to_string();
        if gio::File::for_path(config("voice-position.json"))
            .replace_contents(
                data.as_bytes(),
                None,
                false,
                gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
                gio::Cancellable::NONE,
            )
            .is_err()
        {
            eprintln!("Cannot save voice strip position");
        }
    }
    // Coordinates are fractions of the usable area. Leave the preferred
    // position untouched when a keyboard, rotation or expanded rail clamps it.
    fn rect(self, w: i32, h: i32, rw: i32, rh: i32) -> gtk::gdk::Rectangle {
        let axis = |frac: f64, span: i32, size: i32| {
            let room = (span - size).max(0);
            let inset = 12.min(room / 2);
            ((frac * span as f64).round() as i32 - size / 2).clamp(inset, room - inset)
        };
        gtk::gdk::Rectangle::new(axis(self.x, w, rw), axis(self.y, h, rh), rw, rh)
    }
}
#[test]
fn voice_position_fits_after_rotation_and_expansion() {
    for (w, h) in [(800, 1212), (1280, 475), (710, 932)] {
        for x in [0., 0.5, 1.] {
            for y in [0., 0.5, 1.] {
                for (rw, rh, folded) in [(50, 50, true), (168, 48, false), (168, 188, false)] {
                    let r = Position { x, y, folded }.rect(w, h, rw, rh);
                    assert!(r.x() >= 12 && r.x() + r.width() <= w - 12);
                    assert!(r.y() >= 12 && r.y() + r.height() <= h - 12);
                }
            }
        }
    }
}

struct Strip {
    win: gtk::ApplicationWindow,
    canvas: gtk::Overlay,
    pos: Cell<Position>,
    docked: Cell<Option<shelf::Preferences>>,
    row: gtk::Box,
    minimize: gtk::Button,
    rail: gtk::Box,
    controls: gtk::Box,
    handle: gtk::Button,
    mouse: gtk::ToggleButton,
    edit: gtk::Button,
    mic: gtk::Button,
    cancel: gtk::Button,
    keys: gtk::Box,
    result: gtk::Box,
    note: gtk::Label,
    insert: gtk::Button,
    copy: gtk::Button,
    capture: RefCell<Option<gio::Subprocess>>,
    generation: Cell<u64>,
    canceled: RefCell<Arc<AtomicBool>>,
}
impl Strip {
    // Move the one live control group, not the keyboard, recorder or mouse session.
    fn place(&self, dock: &gtk::Box, visible: Option<shelf::Preferences>) {
        self.docked.set(visible);
        let target = if visible.is_some() { dock } else { &self.row };
        if self.controls.parent().as_ref() != Some(target.upcast_ref()) {
            if let Some(old) = self.controls.parent().and_downcast::<gtk::Box>() {
                old.remove(&self.controls);
            }
            target.append(&self.controls);
        }
        let side = visible.is_some_and(|p| p.position.side());
        self.controls
            .set_orientation(if side { Vertical } else { Horizontal });
        self.edit.set_tooltip_text(Some(if visible.is_some() {
            "编辑键"
        } else {
            "编辑键和收起浮标"
        }));
        self.update_grip();
    }
    // Read each child's own visibility flag. is_visible() also checks its
    // ancestors, including the overlay that this function is about to show.
    fn overlay(&self) {
        let floating = self.docked.get().is_none();
        self.row.set_visible(floating);
        self.minimize.set_visible(floating);
        self.minimize.set_sensitive(!self.result.get_visible());
        self.rail.set_visible(floating || self.keys.get_visible());
        self.win
            .set_visible(floating || self.keys.get_visible() || self.result.get_visible());
        self.canvas.queue_allocate();
    }
    fn new(
        app: &gtk::Application,
        ctl: Control,
        mouse: &gtk::ToggleButton,
        keyboard: &gtk::Button,
    ) -> Rc<Self> {
        let win = layer(app, "clover-voice");
        win.set_resizable(true);
        for edge in [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom] {
            win.set_anchor(edge, true);
        }
        win.set_exclusive_zone(0);
        win.set_layer(Layer::Overlay);
        let canvas = gtk::Overlay::new();
        let rail = v(4);
        rail.add_css_class("shelf");
        rail.add_css_class("voice");
        rail.set_valign(gtk::Align::Center);
        let row = h(0);
        let handle = gtk::Button::new();
        handle.set_cursor_from_name(Some("grab"));
        handle.add_css_class("control-grip");
        row.append(&handle);
        let controls = h(0);
        controls.add_css_class("input-controls");
        controls.append(mouse);
        controls.append(keyboard);
        row.append(&controls);
        rail.append(&row);
        let mic = gtk::Button::new();
        mic.update_property(&[gtk::accessible::Property::Label("语音输入")]);
        controls.append(&mic);
        let keys = v(4);
        let bottom = h(4);
        let edits = gtk::Grid::builder()
            .row_spacing(4)
            .column_spacing(4)
            .column_homogeneous(true)
            .build();
        keys.append(&edits);
        keys.set_visible(false);
        for (i, (glyph, name, code)) in [
            ("↑", "向上", 103),
            ("←", "向左", 105),
            ("→", "向右", 106),
            ("↓", "向下", 108),
            ("⌫", "退格", 14),
            ("Del", "向前删除", 111),
            ("↵", "回车", 28),
        ]
        .into_iter()
        .enumerate()
        {
            let ctl = ctl.clone();
            let b = button(glyph, move || ctl.send(Request::Tap(code, 0)));
            b.set_tooltip_text(Some(name));
            b.update_property(&[gtk::accessible::Property::Label(name)]);
            if code == 28 {
                b.set_hexpand(true);
                bottom.append(&b);
            } else {
                let (x, y) = [(1, 0), (0, 1), (2, 1), (1, 1), (0, 0), (2, 0)][i];
                edits.attach(&b, x, y, 1, 1);
            }
        }
        let minimize = gtk::Button::from_icon_name("view-restore-symbolic");
        minimize.set_tooltip_text(Some("收起操控中心"));
        minimize.update_property(&[gtk::accessible::Property::Label("收起操控中心")]);
        bottom.append(&minimize);
        keys.append(&bottom);
        rail.append(&keys);
        let edit = gtk::Button::new();
        edit.set_icon_name("pan-down-symbolic");
        edit.add_css_class("edit-toggle");
        edit.set_tooltip_text(Some("编辑键和收起浮标"));
        edit.update_property(&[gtk::accessible::Property::Label("编辑键")]);
        controls.append(&edit);
        canvas.add_overlay(&rail);
        let result = v(6);
        result.set_visible(false);
        result.add_css_class("panel");
        result.add_css_class("voice-result");
        result.set_valign(gtk::Align::Center);
        let note = label("");
        note.set_wrap(true);
        note.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        note.set_max_width_chars(26);
        let preview = gtk::ScrolledWindow::builder()
            .child(&note)
            .width_request(264)
            .max_content_height(180)
            .propagate_natural_height(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        result.append(&preview);
        let actions = h(4);
        let insert = settings::primary("插入");
        let copy = gtk::Button::with_label("复制");
        let cancel = gtk::Button::with_label("取消");
        for b in [&insert, &copy, &cancel] {
            actions.append(b)
        }
        result.append(&actions);
        canvas.add_overlay(&result);
        win.set_child(Some(&canvas));
        let s = Rc::new(Self {
            win,
            canvas,
            rail,
            controls,
            handle,
            mouse: mouse.clone(),
            edit,
            pos: Cell::new(Position::load()),
            docked: Cell::new(None),
            row,
            minimize: minimize.clone(),
            mic,
            keys,
            result,
            note,
            insert,
            copy,
            cancel,
            capture: Default::default(),
            generation: Cell::new(0),
            canceled: Default::default(),
        });
        let weak = Rc::downgrade(&s);
        s.mic.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.toggle()
            }
        });
        let weak = Rc::downgrade(&s);
        s.cancel.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.reset()
            }
        });
        let weak = Rc::downgrade(&s);
        s.insert.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.insert_text(ctl.clone());
            }
        });
        let weak = Rc::downgrade(&s);
        s.copy.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.win.clipboard().set_text(&s.note.text());
                s.reset();
            }
        });
        let weak = Rc::downgrade(&s);
        let fold = move |_: &gtk::Button| {
            let Some(s) = weak.upgrade() else { return };
            if s.result.get_visible() {
                return;
            }
            let mut pos = s.pos.get();
            if pos.folded && s.mouse.is_active() {
                s.mouse.set_active(false);
                return;
            }
            pos.folded = !pos.folded;
            s.pos.set(pos);
            s.update_grip();
            pos.save();
        };
        s.handle.connect_clicked(fold.clone());
        minimize.connect_clicked(fold);
        let weak = Rc::downgrade(&s);
        mouse.connect_toggled(move |_| {
            if let Some(s) = weak.upgrade() {
                s.update_grip();
            }
        });
        let weak = Rc::downgrade(&s);
        s.edit.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.keys.set_visible(!s.keys.get_visible());
                s.update_grip();
            }
        });
        s.install_drag();
        s
    }
    fn update_grip(&self) {
        let floating = self.docked.get().is_none();
        let folded = floating && self.pos.get().folded && !self.result.get_visible();
        if folded {
            self.keys.set_visible(false);
        }
        self.edit
            .set_icon_name(match self.docked.get().map(|p| p.position) {
                Some(shelf::Position::Left) if self.keys.get_visible() => "pan-start-symbolic",
                Some(shelf::Position::Right) if self.keys.get_visible() => "pan-end-symbolic",
                Some(shelf::Position::Left) => "pan-end-symbolic",
                Some(shelf::Position::Right) => "pan-start-symbolic",
                Some(shelf::Position::Bottom) if !self.keys.get_visible() => "pan-up-symbolic",
                None if self.keys.get_visible() => "pan-up-symbolic",
                _ => "pan-down-symbolic",
            });
        super::selected(&self.edit, self.keys.get_visible());
        self.overlay();
        self.controls.set_visible(!folded);
        self.handle.set_visible(folded);
        if folded {
            self.rail.add_css_class("folded");
        } else {
            self.rail.remove_css_class("folded");
            return;
        }
        let title = if self.mouse.is_active() {
            self.handle.add_css_class("primary");
            self.handle
                .set_child(Some(&icon("input-mouse-symbolic", 22)));
            "退出虚拟鼠标"
        } else {
            self.handle.remove_css_class("primary");
            let grip = gtk::DrawingArea::builder()
                .content_width(18)
                .content_height(24)
                .build();
            grip.set_draw_func(move |_, c, w, h| {
                c.set_source_rgb(0.08, 0.35, 0.70);
                for x in [-3.5, 3.5] {
                    for y in [-7., 0., 7.] {
                        c.arc(
                            w as f64 / 2. + x,
                            h as f64 / 2. + y,
                            1.7,
                            0.,
                            std::f64::consts::TAU,
                        );
                        let _ = c.fill();
                    }
                }
            });
            self.handle.set_child(Some(&grip));
            "展开操控中心"
        };
        self.handle
            .set_tooltip_text(Some(&format!("{title} · 拖动移动")));
        self.handle
            .update_property(&[gtk::accessible::Property::Label(title)]);
    }
    fn rail_rect(&self) -> gtk::gdk::Rectangle {
        let w = self.rail.measure(Horizontal, -1).1;
        let h = self.rail.measure(Vertical, w).1;
        let width = self.canvas.width();
        let height = self.canvas.height();
        if let Some(p) = self.docked.get() {
            let offset = if p.hide { 84 } else { 12 };
            let (x, y) = match p.position {
                shelf::Position::Bottom => (12, height - h - offset),
                shelf::Position::Left => (offset, 12),
                shelf::Position::Right => (width - w - offset, 12),
            };
            gtk::gdk::Rectangle::new(x.max(0), y.max(0), w, h)
        } else {
            self.pos.get().rect(width, height, w, h)
        }
    }
    fn install_drag(self: &Rc<Self>) {
        // A stationary coordinate space avoids feedback from moving a Wayland
        // surface underneath the gesture. Only the two visible cards take input.
        let weak = Rc::downgrade(self);
        self.canvas.connect_get_child_position(move |_, child| {
            let s = weak.upgrade()?;
            let r = s.rail_rect();
            let region = gtk::cairo::Region::create_rectangle(&gtk::cairo::RectangleInt::new(
                r.x(),
                r.y(),
                r.width(),
                r.height(),
            ));
            let mut allocation = r;
            if s.result.get_visible() {
                let w = s.result.measure(Horizontal, -1).1;
                let h = s.result.measure(Vertical, w).1;
                let right = r.x() + r.width() + 8;
                let x = if right + w + 6 <= s.canvas.width() {
                    right
                } else {
                    (r.x() - w - 8).max(0)
                };
                let y = (r.y() + (r.height() - h) / 2).clamp(0, (s.canvas.height() - h).max(0));
                let _ = region.union_rectangle(&gtk::cairo::RectangleInt::new(x, y, w, h));
                if child == s.result.upcast_ref::<gtk::Widget>() {
                    allocation = gtk::gdk::Rectangle::new(x, y, w, h);
                }
            }
            if let Some(surface) = s.win.surface() {
                surface.set_input_region(&region);
            }
            Some(allocation)
        });
        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let origin = Rc::new(Cell::new((0, 0)));
        let start = origin.clone();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(move |g, x, y| {
            let Some(s) = weak.upgrade() else { return };
            let r = s.rail_rect();
            if s.docked.get().is_some() || !r.contains_point(x as i32, y as i32) {
                g.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            start.set((r.x() + r.width() / 2, r.y() + r.height() / 2));
        });
        let weak = Rc::downgrade(self);
        let moved = Rc::new(Cell::new(false));
        let moving = moved.clone();
        drag.connect_drag_update(move |g, dx, dy| {
            let Some(s) = weak.upgrade() else { return };
            if !moving.get() {
                if dx.hypot(dy) < 9. || !g.set_state(gtk::EventSequenceState::Claimed) {
                    return;
                }
                moving.set(true);
            }
            let (x, y) = origin.get();
            let axis =
                |n: i32, d: f64, span: i32| ((n as f64 + d) / span.max(1) as f64).clamp(0., 1.);
            s.pos.set(Position {
                x: axis(x, dx, s.canvas.width()),
                y: axis(y, dy, s.canvas.height()),
                ..s.pos.get()
            });
            s.canvas.queue_allocate();
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            if moved.replace(false) {
                if let Some(s) = weak.upgrade() {
                    s.pos.get().save();
                }
            }
        });
        self.canvas.add_controller(drag);
    }
    fn insert_text(self: &Rc<Self>, ctl: Control) {
        // Rime may commit ASCII preedit after surrounding Chinese characters.
        // Send the preview in direct mode, then restore the previous input mode.
        let gen = self.generation.get();
        let weak = Rc::downgrade(self);
        self.insert.set_sensitive(false);
        spawn(async move {
            let rime = dock::ime("CurrentInputMethod")
                .await
                .and_then(|v| v.get::<(String,)>())
                .is_some_and(|(name,)| name == "rime");
            let current = || weak.upgrade().filter(|s| s.generation.get() == gen);
            if current().is_none() {
                return;
            }
            let ready = !rime || dock::ime("Deactivate").await.is_some();
            let mut sent = false;
            if let Some(s) = current().filter(|_| ready) {
                let (tx, rx) = async_channel::bounded(1);
                ctl.send(Request::Text(s.note.text().into(), tx));
                sent = rx.recv().await.unwrap_or(false);
            }
            if rime && ready {
                dock::ime("Activate").await;
            }
            if let Some(s) = current() {
                if sent {
                    s.reset()
                } else {
                    s.insert.set_sensitive(true);
                    s.insert.set_label("重试插入");
                }
            }
        });
    }
    fn reset(&self) {
        self.generation.set(self.generation.get() + 1);
        self.canceled.borrow().store(true, Ordering::Relaxed);
        if let Some(p) = self.capture.take() {
            p.force_exit()
        }
        self.mic
            .set_child(Some(&icon("audio-input-microphone-symbolic", 24)));
        self.mic.set_tooltip_text(Some("点按开始录音"));
        self.mic.remove_css_class("recording");
        self.mic.set_sensitive(true);
        self.note.set_text("");
        self.result.set_visible(false);
        self.insert.set_sensitive(true);
        self.insert.set_label("插入");
        self.insert.set_visible(false);
        self.copy.set_visible(false);
        self.keys.set_sensitive(true);
        self.update_grip();
    }
    fn message(&self, text: &str) {
        self.note.set_text(text);
        self.result.set_visible(true);
        self.update_grip();
    }
    fn toggle(self: &Rc<Self>) {
        if let Some(p) = self.capture.take() {
            self.mic.set_sensitive(false);
            self.mic.remove_css_class("recording");
            self.mic
                .set_child(Some(&icon("content-loading-symbolic", 24)));
            self.message("识别中…");
            p.force_exit();
            return;
        }
        self.reset();
        let cfg = load();
        if cfg["provider"]
            .as_str()
            .is_none_or(|id| !PROVIDERS.contains(&id) || !cfg[id]["record"].is_string())
        {
            launch_ui(&["settings", "voice"]);
            return;
        };
        self.mic.set_sensitive(false);
        self.message("正在读取密钥…");
        let gen = self.generation.get();
        let weak = Rc::downgrade(self);
        spawn(async move {
            let service = selected(&cfg).await;
            let Some(s) = weak.upgrade().filter(|s| s.generation.get() == gen) else {
                return;
            };
            s.mic.set_sensitive(true);
            match service {
                Ok(service) => s.record(service),
                Err(msg) => s.message(msg),
            }
        });
    }
    fn record(self: &Rc<Self>, service: Service) {
        let args = [
            "/usr/bin/pacat",
            "--record",
            "--raw",
            "--format=s16le",
            "--rate=16000",
            "--channels=1",
            "--latency-msec=80",
        ];
        let Ok(child) = owned_pipe().spawn(&args.map(std::ffi::OsStr::new)) else {
            self.message("录音服务不可用");
            return;
        };
        let stream = child.stdout_pipe().unwrap();
        self.capture.replace(Some(child));
        self.canceled.replace(Arc::new(AtomicBool::new(false)));
        self.keys.set_sensitive(false);
        self.mic
            .set_child(Some(&icon("media-playback-stop-symbolic", 24)));
        self.mic.add_css_class("recording");
        self.mic.set_tooltip_text(Some("结束并识别"));
        self.message("录音中 · 再点或满 30 秒发送");
        let gen = self.generation.get();
        let weak = Rc::downgrade(self);
        later(30000, move || {
            if let Some(s) = weak
                .upgrade()
                .filter(|s| s.generation.get() == gen && s.capture.borrow().is_some())
            {
                s.toggle()
            }
        });
        let weak = Rc::downgrade(self);
        spawn(async move {
            let mut pcm = Vec::new();
            loop {
                let bytes = stream
                    .read_bytes_future(8192, glib::Priority::DEFAULT)
                    .await;
                let Some(s) = weak.upgrade().filter(|s| s.generation.get() == gen) else {
                    return;
                };
                let Ok(bytes) = bytes else {
                    s.reset();
                    s.message("录音失败，请重试");
                    return;
                };
                if bytes.is_empty() {
                    if s.capture.borrow().is_some() {
                        s.reset();
                        s.message("无法录音，请检查麦克风");
                        return;
                    }
                    break;
                }
                pcm.extend_from_slice(&bytes[..bytes.len().min(MAX_BYTES - pcm.len())]);
                if pcm.len() == MAX_BYTES && s.capture.borrow().is_some() {
                    s.toggle()
                }
            }
            let Some(s) = weak.upgrade() else { return };
            let canceled = s.canceled.borrow().clone();
            drop(s);
            let (tx, rx) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send_blocking(service.recognize(&pcm, &canceled));
            });
            let reply = rx.recv().await;
            let Some(s) = weak.upgrade().filter(|s| s.generation.get() == gen) else {
                return;
            };
            s.reset();
            match reply {
                Ok(Ok(text)) => {
                    s.message(&text);
                    s.insert.set_visible(true);
                    s.copy.set_visible(true);
                }
                Ok(Err(msg)) => s.message(msg),
                Err(_) => s.message("识别失败，请重试"),
            }
        });
    }
}

#[test]
#[ignore = "needs a private test HOME and fresh D-Bus login"]
fn isolated_login() {
    assert_eq!(
        std::env::var("CLOVER_TEST_HOME").unwrap(),
        std::env::var("HOME").unwrap()
    );
    assert!(std::env::var("HOME").unwrap().starts_with("/tmp/"));
    glib::MainContext::default().block_on(async {
        if std::env::var("CLOVER_SEED").as_deref() == Ok("yes") || !automatic(&load()["xfyun"]) {
            unlock("clover-isolated-test".into(), false).await.unwrap();
        }
        if std::env::var("CLOVER_SEED").as_deref() == Ok("yes") {
            update(
                "azure",
                Some(json!({"option":"sample","key":"temporary","secret":""})),
                Storage::Session,
            )
            .await
            .unwrap();
            update(
                "xfyun",
                Some(json!({"option":"sample","key":"sample","secret":"sample"})),
                Storage::Session,
            )
            .await
            .unwrap();
            update(
                "xfyun",
                Some(json!({"option":"sample","key":"","secret":""})),
                Storage::Manual,
            )
            .await
            .unwrap();
        } else {
            assert!(keyring("lookup", "azure", &load()["azure"], None)
                .await
                .is_err());
        }
        if std::env::var("CLOVER_ENABLE_AUTO").is_ok() {
            enable_auto().await.unwrap();
        }
        let service = selected(&load()).await.unwrap();
        assert!(
            service.id == "xfyun"
                && service.key == "sample"
                && service.secret == "sample"
                && service.option == "sample"
        );
        service.check_test_signature();
    });
}
