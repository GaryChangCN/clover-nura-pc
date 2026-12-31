//! Power actions are available only from a local, confirmed button press.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Session(&'static str),
    Boot(&'static str),
}

#[derive(Clone, Copy)]
struct Choice {
    title: &'static str,
    icon: &'static str,
    target: Target,
}

const CHOICES: [Choice; 5] = [
    Choice {
        title: "睡眠",
        icon: "weather-clear-night-symbolic",
        target: Target::Session("Suspend"),
    },
    Choice {
        title: "关机",
        icon: "system-shutdown-symbolic",
        target: Target::Session("PowerOff"),
    },
    Choice {
        title: "重启",
        icon: "system-reboot-symbolic",
        target: Target::Session("Reboot"),
    },
    Choice {
        title: "重启到 Recovery",
        icon: "document-revert-symbolic",
        target: Target::Boot("recovery"),
    },
    Choice {
        title: "重启到 Fastboot",
        icon: "drive-harddisk-usb-symbolic",
        target: Target::Boot("bootloader"),
    },
];

thread_local! {
    static PENDING: Cell<bool> = const { Cell::new(false) };
}

pub fn button() -> gtk::Button {
    let entry = gtk::Button::new();
    let row = h(8);
    row.append(&icon("system-shutdown-symbolic", 21));
    row.append(&label("电源"));
    entry.set_child(Some(&row));
    entry.set_tooltip_text(Some("睡眠、关机与重启"));
    entry.add_css_class("power-button");
    entry
}

pub fn pages(main: &gtk::Box, entry: &gtk::Button) -> gtk::Stack {
    let stack = gtk::Stack::builder()
        .hhomogeneous(false)
        .vhomogeneous(false)
        .build();
    stack.add_named(main, Some("main"));
    let weak = stack.downgrade();
    entry.connect_clicked(move |_| {
        let Some(stack) = weak.upgrade() else { return };
        if stack.child_by_name("power").is_none() {
            stack.add_named(&choices(&stack), Some("power"));
        }
        stack.set_visible_child_name("power");
    });
    stack
}

fn choices(stack: &gtk::Stack) -> gtk::Box {
    let page = v(8);
    pad(&page, 12);
    page.set_width_request(340);
    let bar = h(8);
    let back = gtk::Button::from_icon_name("go-previous-symbolic");
    back.set_tooltip_text(Some("返回"));
    let weak = stack.downgrade();
    back.connect_clicked(move |_| {
        if let Some(stack) = weak.upgrade() {
            stack.set_visible_child_name("main");
        }
    });
    bar.append(&back);
    let heading = stretch("电源");
    heading.add_css_class("heading");
    bar.append(&heading);
    page.append(&bar);
    for choice in CHOICES {
        let weak = stack.downgrade();
        let row = tile(choice.icon, choice.title, move || {
            let Some(stack) = weak.upgrade() else { return };
            if let Some(old) = stack.child_by_name("confirm") {
                stack.remove(&old);
            }
            let panel = confirmation(&stack, choice);
            stack.add_named(&panel, Some("confirm"));
            stack.set_visible_child_name("confirm");
        });
        row.add_css_class("power-row");
        page.append(&row);
    }
    page
}

fn sleep_kind(states: &str) -> &'static str {
    match states.split_whitespace().find(|s| s.starts_with('[')) {
        Some("[deep]") => "深度睡眠",
        Some("[s2idle]") => "浅睡眠",
        _ => "睡眠",
    }
}
#[test]
fn active_sleep_mode() {
    assert_eq!(sleep_kind("[s2idle] deep"), "浅睡眠");
    assert_eq!(sleep_kind("s2idle [deep]"), "深度睡眠");
    assert_eq!(sleep_kind(""), "睡眠");
}
fn confirmation(stack: &gtk::Stack, choice: Choice) -> gtk::Box {
    let page = v(16);
    pad(&page, 18);
    page.set_width_request(340);
    let title = label(&format!("确定要{}吗？", choice.title));
    title.add_css_class("heading");
    page.append(&title);
    let mut detail = match choice.target {
        Target::Session("Suspend") => {
            format!(
                "将进入{}，应用会暂停，网络可能断开。短按电源键唤醒，睡眠不会锁屏。",
                sleep_kind(&read("/sys/power/mem_sleep"))
            )
        }
        Target::Session(_) => "应用将关闭，未保存的内容会丢失。".to_owned(),
        Target::Boot(_) => "管理员验证通过后会立即重启，请先保存文件并关闭应用。".to_owned(),
    };
    if choice.target != Target::Session("Suspend")
        && read("/proc/mounts").contains(" /usr/lib/modules tmpfs ")
    {
        detail.push_str("当前使用临时内核，下次正常开机将恢复原版。");
    }
    let body = label(&detail);
    body.set_wrap(true);
    body.set_max_width_chars(30);
    page.append(&body);
    let buttons = h(12);
    buttons.set_homogeneous(true);
    let weak = stack.downgrade();
    let cancel = super::button("取消", move || {
        if let Some(stack) = weak.upgrade() {
            stack.set_visible_child_name("power");
        }
    });
    cancel.add_css_class("light");
    buttons.append(&cancel);
    let apply = settings::primary(choice.title);
    // A second tap on the same spot must not confirm the previous selection.
    apply.set_sensitive(false);
    let weak = apply.downgrade();
    page.connect_map(move |_| {
        cancel.grab_focus();
        let weak = weak.clone();
        later(500, move || {
            if let Some(b) = weak.upgrade() {
                b.set_sensitive(true);
            }
        });
    });
    apply.connect_clicked(move |b| {
        if !b.is_sensitive() || PENDING.replace(true) {
            return;
        }
        b.set_sensitive(false);
        if let Some(pop) = b
            .ancestor(gtk::Popover::static_type())
            .and_downcast::<gtk::Popover>()
        {
            pop.popdown();
        }
        spawn(async move {
            if let Err(msg) = execute(choice.target).await {
                launch(&["notify-send", choice.title, msg]);
            }
            PENDING.set(false);
        });
    });
    buttons.append(&apply);
    page.append(&buttons);
    page
}

async fn execute(target: Target) -> Result<(), &'static str> {
    match target {
        Target::Session(method) => {
            let bus = gio::bus_get_future(gio::BusType::System)
                .await
                .map_err(|_| "无法连接系统服务")?;
            let app = gio::Application::default().filter(|_| method == "Suspend");
            if let Some(a) = &app {
                // Allow the compositor to quiesce DSI before MDSS clocks stop.
                a.activate_action("prepare-sleep", None);
                glib::timeout_future(Duration::from_millis(450)).await;
            }
            let result = bus
                .call_future(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1",
                    "org.freedesktop.login1.Manager",
                    method,
                    Some(&(true,).to_variant()),
                    None,
                    gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
                    120_000,
                )
                .await;
            if result.is_err() {
                if let Some(a) = app {
                    a.activate_action("cancel-sleep", None);
                }
                return Err("系统未接受请求，请检查正在运行的应用和权限");
            }
            Ok(())
        }
        Target::Boot(mode) => {
            let code = gio::spawn_blocking(move || {
                std::process::Command::new("/usr/bin/pkexec")
                    .args(["--disable-internal-agent", "/usr/bin/reboot-mode", mode])
                    .status()
                    .ok()?
                    .code()
            })
            .await
            .ok()
            .flatten();
            match code {
                Some(0 | 126) => Ok(()),
                Some(127) => Err("未通过管理员验证"),
                _ => Err("无法进入指定启动模式，请检查 reboot-mode"),
            }
        }
    }
}

#[test]
fn power_actions_use_fixed_destinations() {
    assert_eq!(
        CHOICES.map(|c| c.target),
        [
            Target::Session("Suspend"),
            Target::Session("PowerOff"),
            Target::Session("Reboot"),
            Target::Boot("recovery"),
            Target::Boot("bootloader"),
        ]
    );
}
