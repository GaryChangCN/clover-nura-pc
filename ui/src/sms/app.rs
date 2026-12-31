//! Standalone GTK application. Only the Dock owns the WMS receiver.
use super::*;
use std::collections::HashSet;

pub struct Messages {
    win: gtk::ApplicationWindow,
    root: gtk::Box,
    note: gtk::Label,
    title: gtk::Label,
    search: gtk::SearchEntry,
    back: gtk::Button,
    write: gtk::Button,
    list: gtk::Box,
    scroll: gtk::ScrolledWindow,
    thread: RefCell<Option<String>>,
    rows: RefCell<Vec<Item>>,
    busy: Cell<bool>,
    generation: Cell<u64>,
    monitor: Option<gio::FileMonitor>,
}

fn conversations<'a>(rows: &'a [Item], query: &str) -> Vec<&'a Message> {
    let query = query.trim().to_lowercase();
    let mut seen = HashSet::new();
    rows.iter()
        .map(|r| &r.msg)
        .filter(|m| {
            query.is_empty()
                || m.peer.to_lowercase().contains(&query)
                || m.body.to_lowercase().contains(&query)
        })
        .filter(|m| seen.insert(&m.peer))
        .collect()
}

impl Messages {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("短信")
            .default_width(600)
            .default_height(640)
            .icon_name("mail-unread")
            .build();
        win.add_css_class("settings");
        win.add_css_class("messages");
        let header = gtk::HeaderBar::new();
        header.set_decoration_layout(Some(":minimize,maximize,close"));
        header.set_title_widget(Some(&h(0)));
        header.pack_start(&icons::Art::Sms.widget(24));
        header.pack_start(&label("短信"));
        win.set_titlebar(Some(&header));
        let root = v(12);
        pad(&root, 18);
        root.set_margin_top(6);
        win.set_child(Some(&root));
        let bar = h(8);
        let back = gtk::Button::from_icon_name("go-previous-symbolic");
        back.set_tooltip_text(Some("返回会话列表"));
        back.set_visible(false);
        bar.append(&back);
        let title = stretch("会话");
        title.add_css_class("heading");
        bar.append(&title);
        let prefs = gtk::Button::from_icon_name("preferences-system-symbolic");
        prefs.set_tooltip_text(Some("短信与通话设置"));
        prefs.connect_clicked(|_| launch_ui(&["settings", "sms"]));
        bar.append(&prefs);
        let write = settings::primary("新建短信");
        bar.append(&write);
        root.append(&bar);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("搜索号码或短信内容")
            .build();
        root.append(&search);
        let note = label("");
        note.add_css_class("muted");
        note.set_wrap(true);
        note.set_visible(false);
        root.append(&note);
        let list = v(8);
        list.add_css_class("settings-page");
        let scroll = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        root.append(&scroll);
        let monitor = ensure(&folder()).ok().and_then(|_| {
            gio::File::for_path(folder())
                .monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
                .ok()
        });
        let s = Rc::new(Self {
            win,
            root,
            note,
            title,
            search,
            back,
            write,
            list,
            scroll,
            monitor,
            thread: RefCell::new(None),
            rows: RefCell::new(vec![]),
            busy: Cell::new(false),
            generation: Cell::new(0),
        });
        let owner = Rc::downgrade(&s);
        s.win.connect_close_request(move |_| {
            if owner.upgrade().is_some_and(|s| s.busy.get()) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        let owner = Rc::downgrade(&s);
        s.back.connect_clicked(move |_| {
            if let Some(s) = owner.upgrade() {
                s.navigate(None)
            }
        });
        let owner = Rc::downgrade(&s);
        s.write.connect_clicked(move |_| {
            if let Some(s) = owner.upgrade() {
                let peer = s.thread.borrow().clone().unwrap_or_default();
                compose(&s, &peer)
            }
        });
        let owner = Rc::downgrade(&s);
        s.search.connect_search_changed(move |_| {
            if let Some(s) = owner.upgrade() {
                s.render(false)
            }
        });
        if let Some(m) = &s.monitor {
            let owner = Rc::downgrade(&s);
            let pending = Rc::new(Cell::new(false));
            m.connect_changed(move |_, _, _, _| {
                if pending.replace(true) {
                    return;
                }
                let (p, w) = (pending.clone(), owner.clone());
                later(180, move || {
                    p.set(false);
                    if let Some(s) = w.upgrade() {
                        s.refresh()
                    }
                })
            });
        }
        s
    }
    pub fn present(self: &Rc<Self>) {
        self.win.unminimize();
        self.win.present();
        self.refresh();
    }
    fn lock(&self, on: bool) {
        self.busy.set(on);
        self.root.set_sensitive(!on)
    }
    fn message(&self, t: &str) {
        self.note.set_text(t);
        self.note.set_visible(!t.is_empty())
    }
    fn navigate(self: &Rc<Self>, peer: Option<String>) {
        if peer.is_some() {
            self.back.set_visible(true);
            self.back.grab_focus();
        } else {
            self.write.grab_focus();
        }
        self.thread.replace(peer);
        self.message("");
        self.render(true);
    }
    fn scroll_to_bottom(self: &Rc<Self>) {
        // A tick runs before allocation. Defer until after that frame so GTK
        // has applied both the new extent and the viewport's translation.
        let owner = Rc::downgrade(self);
        self.scroll.add_tick_callback(move |_, _| {
            let w = owner.clone();
            glib::idle_add_local_once(move || {
                if let Some(s) = w.upgrade().filter(|s| s.thread.borrow().is_some()) {
                    let a = s.scroll.vadjustment();
                    a.set_value(a.upper() - a.page_size());
                }
            });
            glib::ControlFlow::Break
        });
    }
    fn refresh(self: &Rc<Self>) {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let owner = Rc::downgrade(self);
        spawn(async move {
            let result = gio::spawn_blocking(|| history(&folder())).await;
            let Some(s) = owner.upgrade().filter(|s| s.generation.get() == generation) else {
                return;
            };
            let Ok(Ok(rows)) = result else {
                s.message("无法读取短信记录");
                return;
            };
            if s.thread
                .borrow()
                .as_ref()
                .is_some_and(|p| !rows.iter().any(|i| &i.msg.peer == p))
            {
                s.thread.replace(None);
            }
            s.rows.replace(rows);
            s.render(false);
        })
    }
    fn render(self: &Rc<Self>, entering: bool) {
        let a = self.scroll.vadjustment();
        let follow = entering || a.upper() - a.page_size() - a.value() < 12.0;
        clear(&self.list);
        let rows = self.rows.borrow();
        let peer = self.thread.borrow();
        self.search.set_visible(peer.is_none());
        self.back.set_visible(peer.is_some());
        self.title.set_text(peer.as_deref().unwrap_or("会话"));
        self.write.set_label(if peer.is_some() {
            "回复"
        } else {
            "新建短信"
        });
        self.write
            .set_visible(peer.as_ref().is_none_or(|n| pdu::number(n).is_some()));
        if let Some(peer) = peer.as_ref() {
            let thread = rows
                .iter()
                .filter(|i| &i.msg.peer == peer)
                .take(100)
                .collect::<Vec<_>>();
            for item in thread.into_iter().rev() {
                self.bubble(item)
            }
            if follow {
                self.scroll_to_bottom();
            }
        } else {
            let hits = conversations(&rows, &self.search.text());
            if hits.is_empty() {
                let empty = v(10);
                empty.set_halign(gtk::Align::Center);
                empty.set_margin_top(72);
                empty.append(&icons::Art::Sms.widget(56));
                empty.append(&label(if rows.is_empty() {
                    "暂无短信"
                } else {
                    "没有匹配的会话"
                }));
                self.list.append(&empty);
            }
            for msg in hits.into_iter().take(100) {
                let row = h(14);
                row.append(&icons::Art::Sms.widget(34));
                let lines = v(5);
                let top = h(8);
                let peer = stretch(&msg.peer);
                peer.add_css_class("section");
                top.append(&peer);
                let time = label(&msg.date);
                time.add_css_class("muted");
                top.append(&time);
                lines.append(&top);
                let preview = stretch(&format!(
                    "{}{}",
                    if msg.out { "我：" } else { "" },
                    msg.body.lines().next().unwrap_or("")
                ));
                preview.add_css_class("muted");
                lines.append(&preview);
                row.append(&lines);
                row.append(&icon("go-next-symbolic", 16));
                let target = msg.peer.clone();
                let owner = Rc::downgrade(self);
                let b = button("", move || {
                    if let Some(s) = owner.upgrade() {
                        s.navigate(Some(target.clone()))
                    }
                });
                b.add_css_class("panel");
                b.add_css_class("conversation");
                b.set_child(Some(&row));
                self.list.append(&b)
            }
            self.scroll.vadjustment().set_value(0.);
        }
    }
    fn bubble(self: &Rc<Self>, item: &Item) {
        let msg = &item.msg;
        let card = v(4);
        card.set_halign(if msg.out {
            gtk::Align::End
        } else {
            gtk::Align::Start
        });
        card.add_css_class("bubble");
        if msg.out {
            card.add_css_class("outgoing")
        }
        let body = label(&msg.body);
        body.set_wrap(true);
        body.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        body.set_selectable(true);
        body.set_max_width_chars(32);
        card.append(&body);
        let actions = h(8);
        let time = label(&format!(
            "{}{}",
            if msg.out { "已提交 · " } else { "" },
            msg.date
        ));
        time.add_css_class("muted");
        actions.append(&time);
        let del = gtk::Button::from_icon_name("user-trash-symbolic");
        del.set_tooltip_text(Some("删除此条短信"));
        let owner = Rc::downgrade(self);
        let local = item.files.clone();
        del.connect_clicked(move |_| {
            if let Some(s) = owner.upgrade() {
                let paths = local.clone();
                spawn(async move {
                    if !settings::confirm(
                        &s.win,
                        "删除此条短信？",
                        "只删除本地副本。SIM 卡中的原件会保留。",
                    )
                    .await
                    {
                        return;
                    }
                    let removed = gio::spawn_blocking(move || {
                        paths
                            .iter()
                            .filter_map(|p| fs::remove_file(p).err())
                            .count()
                    })
                    .await;
                    if !matches!(removed, Ok(0)) {
                        s.message("部分记录未能删除")
                    }
                    s.refresh()
                })
            }
        });
        actions.append(&del);
        card.append(&actions);
        self.list.append(&card);
    }
}
fn compose(s: &Rc<Messages>, to: &str) {
    let d = settings::dialog(
        &s.win,
        if to.is_empty() {
            "新建短信"
        } else {
            "回复短信"
        },
    );
    d.set_default_width(460);
    let area = d.content_area();
    let number = gtk::Entry::builder()
        .placeholder_text("收件人号码")
        .input_purpose(gtk::InputPurpose::Phone)
        .text(to)
        .build();
    area.append(&number);
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .left_margin(10)
        .right_margin(10)
        .bottom_margin(10)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .child(&text)
        .min_content_height(110)
        .build();
    area.append(&scroll);
    let counter = label("");
    counter.add_css_class("muted");
    area.append(&counter);
    let submit = d.add_button("发送", gtk::ResponseType::Ok);
    submit.add_css_class("primary");
    let buf = text.buffer();
    let update = {
        let buf = buf.downgrade();
        let n = number.downgrade();
        move || {
            let (Some(n), Some(buf)) = (n.upgrade(), buf.upgrade()) else {
                return;
            };
            let t = buf.text(&buf.start_iter(), &buf.end_iter(), false);
            counter.set_text(&format!(
                "{} / 70  ·  单条短信，运营商可能收费",
                t.encode_utf16().count()
            ));
            submit.set_sensitive(pdu::submit(&n.text(), &t).is_some());
        }
    };
    update();
    let update = Rc::new(update);
    let u = update.clone();
    number.connect_changed(move |_| u());
    buf.connect_changed(move |_| update());
    if !to.is_empty() {
        d.connect_map(move |_| {
            text.grab_focus();
        });
    }
    let s = s.clone();
    spawn(async move {
        loop {
            if d.run_future().await != gtk::ResponseType::Ok {
                break;
            }
            let Some(to) = pdu::number(&number.text()) else {
                continue;
            };
            let message = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            if pdu::submit(&to, &message).is_none() {
                continue;
            }
            let confirm = gtk::Dialog::builder()
                .modal(true)
                .transient_for(&d)
                .destroy_with_parent(true)
                .title("确认发送")
                .build();
            let detail = label(&format!("向 {to} 发送 1 条短信？\n运营商可能收费。"));
            pad(&detail, 18);
            confirm.content_area().append(&detail);
            confirm.add_button("返回", gtk::ResponseType::Cancel);
            confirm
                .add_button("确认发送", gtk::ResponseType::Ok)
                .add_css_class("primary");
            let ok = confirm.run_future().await == gtk::ResponseType::Ok;
            confirm.close();
            if !ok {
                continue;
            }
            d.close();
            s.lock(true);
            s.message("正在提交短信，请勿重复操作…");
            let res = gio::spawn_blocking(move || send(&to, &message)).await;
            s.lock(false);
            s.refresh();
            s.message(match res {
                Ok(Ok(())) => "基带已接受短信，尚未确认送达",
                Ok(Err(e)) => e,
                _ => "发送结果未知，请勿重复发送",
            });
            return;
        }
        d.close();
    });
}

#[test]
fn search_groups_by_sender_and_keeps_matching_preview() {
    let rows = [("123", "new"), ("321", "hello"), ("123", "older")].map(|(peer, body)| Item {
        msg: Message {
            peer: peer.into(),
            body: body.into(),
            date: String::new(),
            out: false,
            part: None,
        },
        files: vec![],
    });
    let all = conversations(&rows, "");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].body, "new");
    assert_eq!(conversations(&rows, "OLd")[0].body, "older");
    assert_eq!(conversations(&rows, "32")[0].peer, "321");
    assert!(conversations(&rows, "none").is_empty());
}
