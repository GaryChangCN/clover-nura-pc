use super::*;
use std::process::Command;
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
        "更新 Clover 桌面与系统工具，保留个人数据。内核、固件和基础系统需用镜像升级。",
    );
    let check = settings::primary("检查更新");
    check.set_valign(gtk::Align::Center);
    line.append(&check);
    settings::add_row(&updates, &line);
    let active = read("/usr/local/lib/clover/current/version");
    if active.is_empty() || !std::path::Path::new(HELPER).is_file() {
        check.set_sensitive(false);
        s.message("此镜像未安装更新工具，请查看构建与安装说明");
    } else if active != VERSION {
        check.set_sensitive(false);
        s.message(&format!("已切换至 {active}，请保存工作并重启"));
    } else {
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
async fn run(args: Vec<String>, admin: bool) -> Result<String, String> {
    gio::spawn_blocking(move || {
        let mut command = if admin {
            let mut p = Command::new("/usr/bin/pkexec");
            p.args(["--disable-internal-agent", HELPER]);
            p
        } else {
            Command::new(HELPER)
        };
        match command.args(args).output() {
            Ok(out) if out.status.success() => {
                Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
            }
            Ok(out) if admin && matches!(out.status.code(), Some(126 | 127)) => {
                Err("未完成管理员验证".to_owned())
            }
            _ if admin => Err("更新未完成，请检查网络、空间和版本兼容性后重试".to_owned()),
            _ => Err("检查失败，请确认网络可用，稍后重试".to_owned()),
        }
    })
    .await
    .unwrap_or_else(|_| Err("更新工具无法运行".to_owned()))
}
async fn update(s: &settings::Settings, old: Option<String>) -> Result<String, String> {
    let (tag, cmd, detail) = if let Some(tag) = old {
        (
            tag.clone(),
            vec!["rollback".to_owned(), tag],
            "将恢复上一版 Clover 桌面与系统工具。".to_owned(),
        )
    } else {
        s.message("正在检查 GitHub 正式版…");
        let line = run(vec!["check".into()], false).await?;
        let parts: Vec<_> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["current", tag] if *tag == VERSION => return Ok("已是最新正式版".into()),
            ["current", tag] => return Ok(format!("本机 {VERSION} 高于当前正式版 {tag}")),
            ["manual", tag] => return Ok(format!("{tag} 未提供兼容更新包，请查看构建与安装说明")),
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
    run(cmd, true).await?;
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
        if read("/usr/local/lib/clover/current/version") != VERSION && s.win.is_visible() {
            s.open("about")
        }
        s.message(&msg);
    });
}
