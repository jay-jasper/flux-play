//! Where the pieces of torrents and the segments of films wait to be played: folders of the system's
//! temporary one that carry the number of the process they belong to.

use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

const BT: &str = "fluxplay-bt-";
const SEGMENTS: &str = "fluxplay-segments";

/// A folder of its own for each engine of this process.
pub fn new_bt_dir() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    std::env::temp_dir().join(format!("{BT}{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

/// Another one each time: two servers of this process may give a session the same name.
pub fn new_segments_dir(session_id: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    std::env::temp_dir().join(SEGMENTS).join(format!("{}-{session_id}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}

/// Whether a process is there. When that cannot be told, it is.
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: signal 0 only asks whether the process is there.
    pid > 0 && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH))
}

#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const QUERY_LIMITED: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const INVALID_PARAMETER: i32 = 87;
    // SAFETY: the handle is asked for its exit code and closed, and used for nothing else.
    unsafe {
        let process = OpenProcess(QUERY_LIMITED, 0, pid);
        if process.is_null() {
            // There is no such process; any other refusal means there is one.
            return std::io::Error::last_os_error().raw_os_error() != Some(INVALID_PARAMETER);
        }
        let mut code = 0;
        let told = GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
        told == 0 || code == STILL_ACTIVE
    }
}

/// A folder with the process it belongs to.
#[derive(Debug, Clone)]
pub struct Place {
    pub path: PathBuf,
    pub pid: u32,
    pub is_bt: bool,
}

fn places_in(temp: &Path) -> Vec<Place> {
    let of = |dir: PathBuf, prefix: &'static str| {
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(move |e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let pid = name.strip_prefix(prefix)?.split('-').next()?.parse().ok()?;
            e.file_type().ok()?.is_dir().then(|| Place { path: e.path(), pid, is_bt: !prefix.is_empty() })
        })
    };
    of(temp.to_path_buf(), BT).chain(of(temp.join(SEGMENTS), "")).collect()
}

pub fn places() -> Vec<Place> {
    places_in(&std::env::temp_dir())
}

fn clear_dead_in(temp: &Path) {
    let own = std::process::id();
    for p in places_in(temp) {
        // An earlier process may have had this one's number.
        if p.pid == own || !alive(p.pid) {
            let _ = std::fs::remove_dir_all(p.path);
        }
    }
}

/// Clears what processes left behind that are no more; once, before this one has anything there.
pub fn clear_dead() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| clear_dead_in(&std::env::temp_dir()));
}

/// What a file with holes takes on the disk, which its length does not tell.
#[cfg(windows)]
fn on_disk(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCompressedFileSizeW(name: *const u16, high: *mut u32) -> u32;
    }
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut high = 0u32;
    // SAFETY: the name ends in 0 and, like `high`, outlives the call.
    let low = unsafe { GetCompressedFileSizeW(name.as_ptr(), &mut high) };
    // All ones is also the answer for a failure; a file of just that size is told by its length.
    (low != u32::MAX).then_some((u64::from(high) << 32) | u64::from(low))
}

/// The bytes a file or folder takes on the disk, and its files. A file that has yet to be filled takes less than its length.
pub fn used(path: &Path) -> (u64, usize) {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return (0, 0) };
    if meta.is_dir() {
        let all = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| used(&e.path()));
        return all.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    }
    #[cfg(unix)]
    let bytes = std::os::unix::fs::MetadataExt::blocks(&meta) * 512;
    #[cfg(windows)]
    let bytes = on_disk(path).unwrap_or(meta.len());
    #[cfg(not(any(unix, windows)))]
    let bytes = meta.len();
    (bytes, usize::from(meta.is_file()))
}

pub fn changed(path: &Path) -> SystemTime {
    std::fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_dead_left_is_cleared() {
        let temp = std::env::temp_dir().join(format!("flux_places_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let mut child = std::process::Command::new("sleep").arg("30").spawn().expect("another process");
        let mut dead = std::process::Command::new("true").spawn().expect("one that ends");
        dead.wait().expect("ended");
        assert!(alive(child.id()) && !alive(dead.id()));
        let make = |name: String| {
            let dir = temp.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("piece"), [1u8; 9000]).unwrap();
            dir
        };
        let kept = [make(format!("{BT}{}", child.id())), make(format!("{SEGMENTS}/{}-t1", child.id())), make("someone-else-9".to_string())];
        let gone = [make(format!("{BT}{}", dead.id())), make(format!("{BT}{}-2", dead.id())), make(format!("{SEGMENTS}/{}-r3", dead.id()))];
        assert!(used(&gone[0]).0 >= 9000 && used(&gone[0]).1 == 1);
        clear_dead_in(&temp);
        assert!(kept.iter().all(|d| d.is_dir()));
        assert!(gone.iter().all(|d| !d.exists()));
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&temp);
    }
}
