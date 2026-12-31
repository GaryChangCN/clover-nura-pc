//! The original Clover artwork in a 36-unit coordinate system.
use super::*;
use gtk::cairo::{Context, LineCap};
fn color(c: &Context, rgb: u32) {
    c.set_source_rgb(
        (rgb >> 16) as f64 / 255.,
        ((rgb >> 8) & 255) as f64 / 255.,
        (rgb & 255) as f64 / 255.,
    )
}
fn rounded(c: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, tint: u32) {
    color(c, tint);
    c.new_sub_path();
    for (i, (a, b)) in [
        (x + w - r, y + r),
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
    ]
    .into_iter()
    .enumerate()
    {
        c.arc(
            a,
            b,
            r,
            (i as f64 - 1.) * std::f64::consts::FRAC_PI_2,
            i as f64 * std::f64::consts::FRAC_PI_2,
        )
    }
    c.close_path();
    let _ = c.fill();
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Supply {
    Battery,
    External,
    Charging,
}
#[derive(Clone, Copy)]
pub enum Art {
    Display,
    Speaker,
    Mic,
    Wallpaper,
    Bluetooth,
    Wifi,
    Hotspot,
    Sms,
    Mobile,
    Launcher,
    Folder,
    Terminal,
    Settings,
    Camera,
    Power(u8, Supply),
}
impl Art {
    fn draw(self, c: &Context) {
        match self {
            Art::Display => {
                rounded(c, 15., 22., 6., 8., 1., 0x657693);
                rounded(c, 8., 29., 20., 3., 1.5, 0x455c7a);
                rounded(c, 1., 5., 34., 21., 4., 0x155dba);
                rounded(c, 4., 8., 28., 15., 1.5, 0x50bafd);
            }
            Art::Speaker => {
                rounded(c, 2., 12., 11., 12., 3., 0x239cda);
                color(c, 0x196ac0);
                c.move_to(10., 12.);
                c.line_to(19., 5.);
                c.line_to(19., 31.);
                c.line_to(10., 24.);
                let _ = c.fill();
                c.set_line_width(3.);
                c.set_line_cap(LineCap::Round);
                for r in [8., 14.] {
                    c.arc(18., 18., r, -0.78, 0.78);
                    let _ = c.stroke();
                }
            }
            Art::Mic => {
                rounded(c, 12., 2., 12., 21., 6., 0x149c97);
                rounded(c, 16.5, 26., 3., 7., 1., 0x156578);
                rounded(c, 11., 31., 14., 3., 1.5, 0x156578);
                c.set_line_width(3.);
                c.set_line_cap(LineCap::Round);
                c.arc(18., 16., 11.5, 0., std::f64::consts::PI);
                let _ = c.stroke();
            }
            Art::Wallpaper => {
                rounded(c, 2., 5., 32., 26., 4., 0x8961d2);
                rounded(c, 5., 8., 26., 20., 2., 0xe5deff);
                rounded(c, 9., 11., 6., 6., 3., 0xf69d39);
                color(c, 0x7653c4);
                c.move_to(5., 27.);
                c.line_to(12., 20.);
                c.line_to(16., 23.);
                c.line_to(24., 15.);
                c.line_to(31., 22.);
                c.line_to(31., 29.);
                c.line_to(5., 29.);
                let _ = c.fill();
            }
            Art::Bluetooth => {
                rounded(c, 5., 1., 26., 34., 13., 0x1675dc);
                color(c, 0xffffff);
                c.set_line_width(2.6);
                c.set_line_join(gtk::cairo::LineJoin::Round);
                c.move_to(11., 12.);
                c.line_to(24., 24.);
                c.line_to(18., 29.);
                c.line_to(18., 7.);
                c.line_to(24., 12.);
                c.line_to(11., 24.);
                let _ = c.stroke();
            }
            Art::Sms => {
                rounded(c, 2., 4., 32., 24., 7., 0x157cbd);
                c.move_to(8., 26.);
                c.line_to(8., 33.);
                c.line_to(17., 26.);
                let _ = c.fill();
                for x in [10., 18., 26.] {
                    rounded(c, x - 2., 14., 4., 4., 2., 0xffffff);
                }
            }
            Art::Hotspot => {
                color(c, 0x1763c6);
                c.arc(18., 18., 3.6, 0., std::f64::consts::TAU);
                let _ = c.fill();
                c.set_line_cap(LineCap::Round);
                c.set_line_width(2.8);
                for r in [9., 15.] {
                    for angle in [0., std::f64::consts::PI] {
                        c.arc(18., 18., r, angle - 0.88, angle + 0.88);
                        let _ = c.stroke();
                    }
                }
            }
            Art::Wifi => {
                color(c, 0x087dbb);
                c.set_line_cap(LineCap::Round);
                c.set_line_width(3.6);
                for r in [9., 15., 21.] {
                    c.arc(18., 29., r, -2.37, -0.77);
                    let _ = c.stroke();
                }
                rounded(c, 15., 26., 6., 6., 3., 0x146cd1);
            }
            Art::Mobile => {
                for i in 0..4 {
                    let height = 8. + i as f64 * 6.;
                    rounded(
                        c,
                        3. + i as f64 * 8.,
                        31. - height,
                        5.5,
                        height,
                        2.,
                        0x16896e,
                    );
                }
            }
            Art::Launcher => {
                for (i, tint) in [0x1763c6, 0x4895ff, 0x4288ed, 0x1754ac]
                    .into_iter()
                    .enumerate()
                {
                    rounded(
                        c,
                        3. + 16. * (i % 2) as f64,
                        3. + 16. * (i / 2) as f64,
                        13.,
                        13.,
                        4.,
                        tint,
                    )
                }
            }
            Art::Folder => {
                rounded(c, 1., 5., 16., 12., 3., 0xe59220);
                rounded(c, 1., 9., 34., 21., 4., 0xe9a131);
                rounded(c, 4., 11., 28., 13., 2., 0xfff8e4);
                rounded(c, 1., 14., 34., 18., 4., 0xffc550);
                rounded(c, 5., 17., 11., 2., 1., 0xffe49e);
            }
            Art::Terminal => {
                rounded(c, 1., 2., 34., 32., 8., 0x21334e);
                c.set_line_width(2.6);
                c.set_line_cap(LineCap::Round);
                color(c, 0xf3f8ff);
                c.move_to(9., 11.);
                c.line_to(15., 17.);
                c.line_to(9., 23.);
                let _ = c.stroke();
                color(c, 0x79d4ff);
                c.move_to(18., 23.);
                c.line_to(26., 23.);
                let _ = c.stroke();
            }
            Art::Settings => {
                rounded(c, 2., 2., 32., 32., 7., 0x22364e);
                for (y, x, tint) in [(12., 22., 0x66b9ff), (24., 13., 0xf0f7ff)] {
                    rounded(c, 7., y - 1., 22., 2., 1., 0x9dafc1);
                    rounded(c, x - 3., y - 3., 6., 6., 3., tint);
                }
            }
            Art::Camera => {
                rounded(c, 10., 3., 16., 8., 3., 0x426491);
                rounded(c, 1., 7., 34., 25., 6., 0x243c60);
                rounded(c, 4., 10., 5., 2., 1., 0x90def7);
                for (radius, tint) in [(10., 0xd7eaff), (8., 0x1763c6), (5., 0x122e58)] {
                    rounded(
                        c,
                        18. - radius,
                        19. - radius,
                        radius * 2.,
                        radius * 2.,
                        radius,
                        tint,
                    );
                }
                rounded(c, 15., 15., 4., 4., 2., 0xb2edff);
            }
            Art::Power(pct, supply) => {
                rounded(c, 0., 8., 32., 20., 5., 0x536682);
                rounded(c, 2., 10., 28., 16., 3., 0xf9fbfe);
                rounded(c, 33., 14., 3., 8., 1.5, 0x536682);
                if pct > 0 {
                    rounded(
                        c,
                        4.,
                        12.,
                        (pct.min(100) as f64 * 0.24).max(3.),
                        12.,
                        1.5,
                        if supply == Supply::Charging {
                            0x168651
                        } else if pct < 16 {
                            0xbc3c36
                        } else {
                            0x253d58
                        },
                    );
                }
                if supply != Supply::Battery {
                    // A plug for external power, a bolt only when actively charging.
                    rounded(c, 17., 15., 19., 19., 9.5, 0xf9fbfe);
                    if supply == Supply::Charging {
                        color(c, 0x08744b);
                        c.move_to(28., 16.);
                        for (x, y) in [(19., 26.), (25., 26.), (24., 33.), (34., 22.), (28., 22.)] {
                            c.line_to(x, y);
                        }
                        c.close_path();
                        let _ = c.fill();
                    } else {
                        for x in [22., 28.] {
                            rounded(c, x, 18., 3., 6., 1., 0x155dba);
                        }
                        rounded(c, 20., 22., 13., 7., 3., 0x155dba);
                        rounded(c, 25., 27., 3., 5., 1., 0x155dba);
                    }
                }
            }
        }
    }
    pub fn widget(self, size: i32) -> gtk::DrawingArea {
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .build();
        area.set_draw_func(move |_, c, w, h| {
            let px = w.min(h) as f64;
            c.translate((w as f64 - px) / 2., (h as f64 - px) / 2.);
            c.scale(px / 36., px / 36.);
            self.draw(c)
        });
        area
    }
}
pub fn application(id: &str, symbol: &str, size: i32) -> gtk::Widget {
    let art = match id {
        "pcmanfm-qt" => Art::Folder,
        "alacritty" | "opencode" | "foot" => Art::Terminal,
        "clover-settings" => Art::Settings,
        "clover-camera" => Art::Camera,
        "clover-sms" => Art::Sms,
        _ => {
            let image = icon(symbol, size);
            if !gtk::IconTheme::for_display(&image.display()).has_icon(symbol) {
                image.set_icon_name(Some("application-x-executable"))
            }
            return image.upcast();
        }
    };
    art.widget(size).upcast()
}
