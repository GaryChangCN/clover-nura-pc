use super::*;
use settings::{add_row, group, heading, segments, setting, Settings};
use shelf::{Position, Preferences, Size};

fn choices<T: Copy + PartialEq + 'static>(
    owner: &Rc<Settings>,
    symbol: &str,
    title: &str,
    current: T,
    options: [(&str, T); 3],
    assign: fn(&mut Preferences, T),
) -> gtk::Box {
    let line = setting(symbol, title, "");
    let strip = segments();
    line.append(&strip);
    let buttons = options.map(|(text, _)| gtk::Button::with_label(text));
    let choices = buttons.each_ref().map(|b| b.downgrade());
    for (i, button) in buttons.iter().enumerate() {
        let value = options[i].1;
        button.set_width_request(72);
        selected(button, current == value);
        let weak = Rc::downgrade(owner);
        let choices = choices.clone();
        button.connect_clicked(move |_| {
            let Some(s) = weak.upgrade() else { return };
            let mut prefs = Preferences::load();
            assign(&mut prefs, value);
            if prefs.save().is_err() {
                s.message("未能保存 Dock 偏好");
                return;
            }
            s.message("");
            for (j, item) in choices.iter().enumerate() {
                if let Some(b) = item.upgrade() {
                    selected(&b, i == j)
                }
            }
        });
        strip.append(button);
    }
    line
}
pub fn page(owner: &Rc<Settings>, page: &gtk::Box) {
    page.append(&heading("任务栏与壁纸"));
    page.append(&settings::section("任务栏"));
    let prefs = Preferences::load();
    let dock = group();
    page.append(&dock);
    add_row(
        &dock,
        &choices(
            owner,
            "view-grid-symbolic",
            "位置",
            prefs.position,
            [
                ("左侧", Position::Left),
                ("底部", Position::Bottom),
                ("右侧", Position::Right),
            ],
            |p, v| p.position = v,
        ),
    );
    add_row(
        &dock,
        &choices(
            owner,
            "zoom-in-symbolic",
            "大小",
            prefs.size,
            [
                ("小", Size::Compact),
                ("标准", Size::Standard),
                ("大", Size::Large),
            ],
            |p, v| p.size = v,
        ),
    );
    let line = setting(
        "view-reveal-symbolic",
        "自动隐藏",
        "从短条向屏内滑动，或将鼠标停在短条上",
    );
    let switch = gtk::Switch::new();
    switch.set_valign(gtk::Align::Center);
    switch.set_active(prefs.hide);
    let weak = Rc::downgrade(owner);
    switch.connect_state_set(move |_, enabled| {
        let mut p = Preferences::load();
        p.hide = enabled;
        if p.save().is_err() {
            if let Some(s) = weak.upgrade() {
                s.message("未能保存 Dock 偏好")
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    line.append(&switch);
    add_row(&dock, &line);
    page.append(&settings::section("壁纸"));
    let line = h(18);
    line.add_css_class("panel");
    let picture = gtk::Picture::new();
    picture.set_size_request(156, 132);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk::ContentFit::Cover);
    picture.add_css_class("wall-preview");
    picture.set_overflow(gtk::Overflow::Hidden);
    line.append(&picture);
    let controls = v(8);
    controls.set_width_request(188);
    controls.set_valign(gtk::Align::Center);
    controls.set_hexpand(true);
    let daily = tile("weather-clear-symbolic", "Bing 每日壁纸", || {});
    let choose = tile("folder-open-symbolic", "选择本地图片…", || {});
    controls.append(&daily);
    controls.append(&choose);
    line.append(&controls);
    page.append(&line);
    let (a, b) = (daily.downgrade(), choose.downgrade());
    let refresh = Rc::new(move || {
        let local = background::is_local();
        if let (Some(a), Some(b)) = (a.upgrade(), b.upgrade()) {
            selected(&a, !local);
            selected(&b, local)
        }
        let preview =
            gdk_pixbuf::Pixbuf::from_file_at_scale(background::active(), 304, 184, true).ok();
        let texture = preview.as_ref().map(gtk::gdk::Texture::for_pixbuf);
        picture.set_paintable(texture.as_ref());
    });
    refresh();
    let update = refresh.clone();
    let weak = Rc::downgrade(owner);
    daily.connect_clicked(move |_| {
        if let Some(s) = weak.upgrade() {
            if background::use_daily().is_ok() {
                s.message("");
                update()
            } else {
                s.message("无法切换每日壁纸")
            }
        }
    });
    let weak = Rc::downgrade(owner);
    choose.connect_clicked(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let update = refresh.clone();
        let epoch = s.epoch.get();
        spawn(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("JPEG、PNG"));
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/png");
            let filters = gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);
            let dialog = gtk::FileDialog::builder()
                .title("选择壁纸")
                .filters(&filters)
                .default_filter(&filter)
                .accept_label("设为壁纸")
                .build();
            let Ok(file) = dialog.open_future(Some(&s.win)).await else {
                return;
            };
            let Some(path) = file.path() else {
                s.message("请先将图片保存到本地");
                return;
            };
            if s.epoch.get() != epoch {
                return;
            }
            s.lock(true);
            let result = gio::spawn_blocking(move || background::use_local(&path)).await;
            s.lock(false);
            match result {
                Ok(Ok(())) => {
                    s.message("");
                    update()
                }
                Ok(Err(error)) => s.message(&error),
                Err(_) => s.message("无法解码图片，请换一张重试"),
            }
        })
    });
}
