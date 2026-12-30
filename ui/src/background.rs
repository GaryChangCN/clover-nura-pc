//! A single managed local image survives moves and removable-storage changes.
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
pub fn preference() -> PathBuf {
    glib::user_config_dir().join("clover/wallpaper")
}
pub fn daily() -> PathBuf {
    glib::user_cache_dir().join("clover-wallpaper/daily.jpg")
}
pub fn local() -> PathBuf {
    glib::user_data_dir().join("clover/local-wallpaper")
}
pub fn is_local() -> bool {
    fs::read_to_string(preference()).is_ok_and(|s| s.trim() == "local")
}
pub fn active() -> PathBuf {
    if is_local() {
        local()
    } else {
        daily()
    }
}
pub fn atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    glib::file_set_contents(path, contents).map_err(io::Error::other)
}
pub fn use_daily() -> io::Result<()> {
    atomic(&preference(), b"daily\n")
}
pub fn use_local(path: &Path) -> Result<(), String> {
    const LIMIT: u64 = 32 * 1024 * 1024;
    let fail = |_| "无法读取所选图片".to_string();
    if !path.is_file() {
        return Err(fail(()));
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut data))
        .map_err(|_| fail(()))?;
    if data.len() as u64 > LIMIT {
        return Err("请选择 32 MiB 以内的图片".into());
    }
    if !(data.starts_with(b"\xff\xd8\xff") || data.starts_with(b"\x89PNG\r\n\x1a\n")) {
        return Err("请选择 JPEG 或 PNG 图片".into());
    }
    validate(&data, 1, 1)?;
    atomic(&local(), &data)
        .and_then(|_| atomic(&preference(), b"local\n"))
        .map_err(|_| "无法保存壁纸".into())
}
pub fn validate(bytes: &[u8], min_w: i32, min_h: i32) -> Result<(), String> {
    use gdk_pixbuf::prelude::*;
    let loader = gdk_pixbuf::PixbufLoader::new();
    let valid = std::rc::Rc::new(std::cell::Cell::new(false));
    let ok = valid.clone();
    loader.connect_size_prepared(move |loader, w, h| {
        ok.set(w >= min_w && h >= min_h && (w as i64) * (h as i64) <= 40_000_000);
        if !ok.get() {
            loader.set_size(1, 1)
        }
    });
    let write = loader.write(bytes);
    let close = loader.close();
    if !valid.get() || write.is_err() || close.is_err() || loader.pixbuf().is_none() {
        return Err("图片损坏或尺寸不支持".into());
    }
    Ok(())
}
