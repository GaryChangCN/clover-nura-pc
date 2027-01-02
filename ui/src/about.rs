use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};
const HELPER: &str = "/usr/local/sbin/clover-update";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn page(s: &Rc<settings::Settings>, root: &gtk::Box) {
    root.append(&settings::heading("关于与更新"));
    let info = settings::group();
    let model = settings::setting(
        "computer-symbolic",
        "Clover Nura PC",
        &format!("小米平板 4 LTE  ·  ARM64  ·  {VERSION}"),
    );
    settings::add_row(&info, &model);
    let linux = read("/proc/sys/kernel/osrelease");
    settings::add_row(
        &info,
        &settings::setting(
            "applications-system-symbolic",
            "postmarketOS / Nura",
            &format!("Linux {linux}  ·  Wayland / labwc"),
        ),
    );
    root.append(&info);
    root.append(&settings::section("系统更新"));
    let updates = settings::group();
    let line = settings::setting(
        "software-update-available-symbolic",
        "正式版",
        "在线更新内核、驱动、桌面和系统服务，保留个人数据。发行版和固件另行升级。",
    );
    let check = settings::primary("检查更新");
    check.set_valign(gtk::Align::Center);
    line.append(&check);
    settings::add_row(&updates, &line);
    let active = read("/usr/local/lib/clover/current/version");
    if active.is_empty() || !std::path::Path::new(HELPER).is_file() {
        check.set_sensitive(false);
        s.message("此镜像未安装更新工具，请查看构建与安装说明");
    } else if !read("/usr/local/lib/clover/ota-pending").is_empty() {
        check.set_sensitive(false);
        s.message("更新待确认。安装后请重启，首次进入桌面请等待系统检查完成。");
    } else if active != VERSION {
        check.set_sensitive(false);
        s.message(&format!("已切换至 {active}，请保存工作并重启"));
    } else {
        if !read("/usr/local/lib/clover/ota-reverted").is_empty() {
            s.message("上次系统更新未通过启动检查，已还原旧版本。请确认内核版本后再更新。");
        }
        let weak = Rc::downgrade(s);
        check.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                start(s, None)
            }
        });
        if let Ok(out) = Command::new(HELPER).arg("previous").output() {
            if out.status.success() {
                let old = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let row = settings::setting("edit-undo-symbolic", "上一版本", &old);
                let weak = Rc::downgrade(s);
                row.append(&button("回退", move || {
                    if let Some(s) = weak.upgrade() {
                        start(s, Some(old.clone()))
                    }
                }));
                settings::add_row(&updates, &row);
            }
        }
    }
    root.append(&updates);
    root.append(&settings::section("项目"));
    let links = settings::group();
    for (title, url) in [
        ("项目官网", "https://garychang.cn/clover-nura-pc/"),
        (
            "GitHub 仓库",
            "https://github.com/GaryChangCN/clover-nura-pc",
        ),
        (
            "更新日志",
            "https://github.com/GaryChangCN/clover-nura-pc/blob/main/CHANGELOG.md",
        ),
        (
            "构建与安装",
            "https://github.com/GaryChangCN/clover-nura-pc/blob/main/docs/release.md",
        ),
        (
            "开源许可 · MIT",
            "https://github.com/GaryChangCN/clover-nura-pc/blob/main/LICENSE",
        ),
    ] {
        let row = settings::row(title, "");
        row.append(&button("打开 ↗", move || {
            launch(&["/usr/local/bin/clover-firefox", url])
        }));
        settings::add_row(&links, &row);
    }
    root.append(&links);
}
async fn check_release() -> Result<String, String> {
    gio::spawn_blocking(|| {
        let out = Command::new(HELPER)
            .arg("check")
            .output()
            .map_err(|_| "更新工具无法运行")?;
        if !out.status.success() {
            return Err("检查失败，请确认网络可用，稍后重试".to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    })
    .await
    .unwrap_or_else(|_| Err("更新工具无法运行".into()))
}

enum Progress {
    Control(std::process::ChildStdin),
    Download(u8),
    Verified,
    Paused,
}
async fn apply(s: &settings::Settings, args: Vec<String>) -> Result<(), String> {
    let (tx, rx) = async_channel::unbounded();
    let task = gio::spawn_blocking(move || -> Result<(), String> {
        let mut child = Command::new("/usr/bin/pkexec")
            .args(["--disable-internal-agent", HELPER])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| "更新工具无法运行")?;
        if let Some(input) = child.stdin.take() {
            let _ = tx.send_blocking(Progress::Control(input));
        }
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let state = match line.as_str() {
                    "verified" => Progress::Verified,
                    "paused" => Progress::Paused,
                    _ => match line
                        .strip_prefix("download ")
                        .and_then(|n| n.parse::<u8>().ok())
                    {
                        Some(n @ 0..=100) => Progress::Download(n),
                        _ => continue,
                    },
                };
                let _ = tx.send_blocking(state);
            }
        }
        let out = child.wait_with_output().map_err(|_| "无法获取更新结果")?;
        if out.status.success() {
            return Ok(());
        }
        if matches!(out.status.code(), Some(126 | 127)) {
            return Err("未完成管理员验证".into());
        }
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.contains("recovery required") {
            "恢复未完成，请保持供电，暂勿重启，检查本机更新备份"
        } else if err.contains("interrupted download") {
            "网络中断。再次检查更新可继续下载"
        } else if err.contains("disk space") {
            "可用空间不足，请至少留出 1 GiB"
        } else if err.contains("low battery") {
            "请充电至 60% 以上后重试"
        } else if err.contains("invalid digest") {
            "下载文件校验失败，已清除损坏的缓存"
        } else {
            "操作未完成，请检查网络、版本和设备兼容性"
        };
        Err(msg.into())
    });
    let body = s.note.parent().and_then(|w| w.downcast::<gtk::Box>().ok());
    let pipe = Rc::new(std::cell::RefCell::new(None::<std::process::ChildStdin>));
    let control = pipe.clone();
    let pause = button("暂停下载", move || {
        if let Some(mut p) = control.borrow_mut().take() {
            let _ = p.write_all(b"P");
        }
    });
    pause.set_halign(gtk::Align::End);
    pause.set_visible(false);
    if let Some(body) = &body {
        body.append(&pause);
    }
    let mut paused = false;
    while let Ok(event) = rx.recv().await {
        match event {
            Progress::Control(stdin) => *pipe.borrow_mut() = Some(stdin),
            Progress::Download(percent) => {
                pause.set_visible(pipe.borrow().is_some());
                s.message(&format!("正在下载更新  {percent}%"));
            }
            Progress::Verified => {
                pause.set_visible(false);
                s.message("下载校验通过，正在准备和安装。请保持供电，切勿关机。");
            }
            Progress::Paused => paused = true,
        }
    }
    if let Some(body) = body {
        body.remove(&pause);
    }
    let result = task
        .await
        .unwrap_or_else(|_| Err("更新工具无法运行".into()));
    if paused {
        return Err("下载已暂停。再次检查更新可从断点继续".into());
    }
    result
}

async fn update(s: &settings::Settings, old: Option<String>) -> Result<String, String> {
    let (tag, cmd, detail) = if let Some(tag) = old {
        (
            tag.clone(),
            vec!["rollback".to_owned(), tag],
            if !read("/usr/local/lib/clover/current/ota-from").is_empty() {
                "将恢复上次备份的内核、驱动、桌面和系统服务。请保持供电，切勿强制关机。".to_owned()
            } else {
                "将恢复上一版 Clover 桌面与系统工具。".to_owned()
            },
        )
    } else {
        s.message("正在检查 GitHub 正式版…");
        let line = check_release().await?;
        let parts: Vec<_> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["current", tag] if *tag == VERSION => return Ok("已是最新正式版".into()),
            ["current", tag] => return Ok(format!("本机 {VERSION} 高于当前正式版 {tag}")),
            ["manual", tag] => return Ok(format!("{tag} 未提供兼容更新包，请查看构建与安装说明")),
            ["system", tag, sha, size] => {
                let mb = size
                    .parse::<u64>()
                    .map_err(|_| "更新包大小无效")?
                    .div_ceil(1 << 20);
                if read("/sys/class/power_supply/qcom-battery/capacity")
                    .parse::<u8>()
                    .unwrap_or(0)
                    < 60
                {
                    return Err("系统升级需要至少 60% 电量，请充电后重试".into());
                }
                let verb = if *tag == VERSION {
                    "补齐本版内核、驱动和系统服务"
                } else {
                    "升级内核、驱动、桌面和系统服务"
                };
                let detail = format!("约 {mb} MiB，将{verb}。需要至少 1 GiB 可用空间。会备份原引导，必要时写入 boot。断电可能导致无法开机，请保持供电。");
                (
                    tag.to_string(),
                    vec!["install-system".into(), tag.to_string(), sha.to_string()],
                    detail,
                )
            }
            ["ready", tag, sha, size] => {
                let mb = size.parse::<u64>().unwrap_or(0).div_ceil(1 << 20);
                (
                    tag.to_string(),
                    vec!["install".into(), tag.to_string(), sha.to_string()],
                    format!("将从 GitHub 下载约 {mb} MiB，更新 Clover 桌面与系统工具。"),
                )
            }
            _ => return Err("无法读取更新信息".into()),
        }
    };
    if !s.win.is_visible()
        || !settings::confirm(
            &s.win,
            &format!("切换到 {tag}？"),
            &format!("{detail}保留个人文件，完成后请保存工作并重启。"),
        )
        .await
    {
        return Ok("已取消".into());
    }
    s.message("请完成管理员验证，正在准备并校验系统组件…");
    apply(s, cmd).await?;
    Ok(format!("已切换到 {tag}。请保存工作，通过电源菜单重启。"))
}
fn start(s: Rc<settings::Settings>, old: Option<String>) {
    if s.busy.get() {
        return;
    }
    s.lock(true);
    spawn(async move {
        let msg = update(&s, old).await.unwrap_or_else(|e| e);
        s.lock(false);
        if (read("/usr/local/lib/clover/current/version") != VERSION
            || !read("/usr/local/lib/clover/ota-pending").is_empty())
            && s.win.is_visible()
        {
            s.open("about")
        }
        s.message(&msg);
    });
}
