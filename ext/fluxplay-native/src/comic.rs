//! Comics of this computer: a folder of pictures, or one packed as CBZ or ZIP.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flux_core::{FluxError, FluxResult};
use serde_json::{Value, json};
use zip::ZipArchive;

use crate::tools::{list_comic_images, nat_key};

/// The most a page, and all of them, may take unpacked: a small file can hold a huge one.
const PAGE: u64 = 64 << 20;
const WHOLE: u64 = 4 << 30;
const PAGES: usize = 5000;
/// How many unpacked comics are kept to be opened again at once.
const KEPT: usize = 3;

fn bad(why: impl Into<String>) -> FluxError {
    FluxError::ParseError(why.into())
}

fn ending(name: &str) -> Option<String> {
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif").then_some(ext)
}

/// Opens a comic: `{ title, images }`, the pictures in the order they are read.
pub fn open(path: &str, cache: &Path) -> FluxResult<Value> {
    let path = Path::new(path.trim());
    let name = |p: Option<&std::ffi::OsStr>| p.and_then(|s| s.to_str()).unwrap_or("本地漫画").to_string();
    let (title, images) = if path.is_dir() {
        (name(path.file_name()), list_comic_images(&path.to_string_lossy())?)
    } else {
        (name(path.file_stem()), unpacked(path, cache)?)
    };
    if images.is_empty() {
        return Err(bad("里面没有找到图片（jpg、png、webp、gif、avif）"));
    }
    Ok(json!({ "title": title, "images": images }))
}

/// Where the pages of this very file are unpacked to: another version of it has a place of its own.
fn place_of(path: &Path, cache: &Path) -> FluxResult<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let about = path.metadata().map_err(|_| FluxError::NotFound("这本漫画不在了，可能被移动或删除".to_string()))?;
    let mut h = DefaultHasher::new();
    (path, about.len(), about.modified().ok()).hash(&mut h);
    Ok(cache.join(format!("{:016x}", h.finish())))
}

fn unpacked(path: &Path, cache: &Path) -> FluxResult<Vec<String>> {
    let dir = place_of(path, cache)?;
    if !dir.is_dir() {
        // Under another name until it is whole, as the app may be closed meanwhile.
        let part = dir.with_extension("part");
        let _ = std::fs::remove_dir_all(&part);
        let done = unpack(path, &part).and_then(|()| std::fs::rename(&part, &dir).map_err(|e| bad(e.to_string())));
        if let Err(e) = done {
            let _ = std::fs::remove_dir_all(&part);
            return Err(e);
        }
    }
    // What was read last is kept the longest.
    let _ = File::open(&dir).and_then(|d| d.set_modified(SystemTime::now()));
    forget_old(cache);
    list_comic_images(&dir.to_string_lossy())
}

fn unpack(path: &Path, to: &Path) -> FluxResult<()> {
    let file = File::open(path).map_err(|e| bad(format!("打不开这本漫画：{e}")))?;
    let mut zip = ZipArchive::new(file).map_err(|_| bad("这个文件不是完整的 CBZ 或 ZIP；CBR 和 RAR 还不支持"))?;
    let mut pages: Vec<(String, usize, String)> = vec![];
    for i in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(i).map(|n| n.map(|n| n.into_owned())) else { continue };
        // What macOS and others add beside the pages.
        if name.split(['/', '\\']).any(|part| part.starts_with('.') || part == "__MACOSX") {
            continue;
        }
        if let Some(ext) = ending(&name) {
            pages.push((name, i, ext));
        }
    }
    if pages.len() > PAGES {
        return Err(bad("这本漫画的页数太多，没有打开"));
    }
    pages.sort_by_cached_key(|(name, ..)| nat_key(name));
    std::fs::create_dir_all(to).map_err(|e| bad(format!("没有地方放解压的图片：{e}")))?;
    let mut left = WHOLE;
    for (n, (name, i, ext)) in pages.iter().enumerate() {
        let page = zip.by_index(*i).map_err(|e| match e {
            zip::result::ZipError::UnsupportedArchive(_) => bad("这本漫画加了密码，或用了不支持的压缩方式"),
            _ => bad(format!("{name} 读不出来")),
        })?;
        let limit = PAGE.min(left);
        // Named by their order: the names within lead nowhere else.
        let mut out = File::create(to.join(format!("{n:05}.{ext}"))).map_err(|e| bad(e.to_string()))?;
        let wrote = std::io::copy(&mut page.take(limit + 1), &mut out).map_err(|e| bad(format!("{name} 读不出来：{e}")))?;
        if wrote > limit {
            return Err(bad("这本漫画解压后太大，没有打开"));
        }
        left -= wrote;
    }
    Ok(())
}

fn forget_old(cache: &Path) {
    let Ok(all) = std::fs::read_dir(cache) else { return };
    let mut dirs: Vec<(SystemTime, PathBuf)> =
        all.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).filter(|(_, p)| p.is_dir()).collect();
    dirs.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, dir) in dirs.into_iter().skip(KEPT) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn pack(to: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(to).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_packed_comic_is_read_in_order_and_stays_in_its_place() {
        let dir = std::env::temp_dir().join(format!("flux-comic-{}", std::process::id()));
        let cache = dir.join("cache");
        std::fs::create_dir_all(&dir).unwrap();
        let book = dir.join("第一卷.cbz");
        pack(&book, &[("v/10.jpg", b"ten"), ("v/2.PNG", b"two"), ("../../out.jpg", b"up"), ("v/note.txt", b"no"), ("__MACOSX/v/._2.png", b"no"), ("v/.x.jpg", b"no")]);
        let of = open(book.to_str().unwrap(), &cache).unwrap();
        assert_eq!(of["title"], "第一卷");
        let images: Vec<PathBuf> = of["images"].as_array().unwrap().iter().map(|i| PathBuf::from(i.as_str().unwrap())).collect();
        let held: Vec<String> = images.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        assert_eq!(held, ["two", "ten"]);
        assert!(images.iter().all(|p| p.starts_with(&cache)) && !dir.join("out.jpg").exists());

        for n in 0..5 {
            let other = dir.join(format!("{n}.zip"));
            pack(&other, &[("1.jpg", format!("{n}").as_bytes())]);
            open(other.to_str().unwrap(), &cache).unwrap();
        }
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), KEPT);

        std::fs::write(dir.join("no.cbz"), b"not a zip").unwrap();
        let said = |name: &str| open(dir.join(name).to_str().unwrap(), &cache).unwrap_err().to_string();
        assert!(said("no.cbz").contains("CBZ"));
        assert!(said("gone.cbz").contains("不在了"));
        pack(&dir.join("text.cbz"), &[("a.txt", b"x")]);
        assert!(said("text.cbz").contains("没有找到图片"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
