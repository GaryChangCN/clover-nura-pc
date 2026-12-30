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
#[derive(Clone, Copy)]
pub enum Art {
    Launcher,
    Folder,
    Terminal,
    Settings,
    Camera,
    Power(u8, bool),
}
impl Art {
    fn draw(self, c: &Context) {
        match self {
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
            Art::Power(pct, charging) => {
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
                        if charging {
                            0x168651
                        } else if pct < 16 {
                            0xbc3c36
                        } else {
                            0x253d58
                        },
                    );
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
