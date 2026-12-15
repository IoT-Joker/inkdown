//! A second normal launch delivers documents to the existing primary window.
//! Explicit new windows, different builds and test profiles stay independent.
use super::*;
use std::{
    collections::{VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::LazyLock,
};
use windows_sys::Win32::System::{DataExchange::COPYDATASTRUCT, Threading::CreateMutexW};

const KIND: usize = 0x494e4b32;
const OPEN: u32 = WM_APP + 71;
const PROP: &str = "InkdownRust.Profile";
static PROFILE: LazyLock<usize> = LazyLock::new(|| {
    let mut hash = DefaultHasher::new();
    std::env::current_exe().ok().hash(&mut hash);
    std::env::var_os("INKDOWN_RUST_HOME").hash(&mut hash);
    std::env::var_os("LOCALAPPDATA").hash(&mut hash);
    (hash.finish() as usize).max(1)
});
thread_local! {static PENDING:RefCell<VecDeque<Vec<PathBuf>>>=const{RefCell::new(VecDeque::new())};}
pub const REQUEST: u32 = OPEN;

pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
fn valid(p: &Path) -> bool {
    let Some(path) = p.to_str() else {
        return false;
    };
    let b = path.as_bytes();
    p.is_absolute()
        && b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
        && !path[2..].contains(':')
        && !path.chars().any(char::is_control)
        && workspace::document_path(p)
}
fn decode(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    let (key, paths): (usize, Vec<PathBuf>) = serde_json::from_slice(bytes).ok()?;
    (key == *PROFILE && paths.len() <= 64 && paths.iter().all(|p| valid(p))).then_some(paths)
}
fn first_window() -> HWND {
    unsafe {
        let mut prev = null_mut();
        let class = wide("InkdownRustWindow");
        let prop = wide(PROP);
        loop {
            let h = FindWindowExW(null_mut(), prev, class.as_ptr(), null());
            if h.is_null() || GetPropW(h, prop.as_ptr()) as usize == *PROFILE {
                return h;
            }
            prev = h;
        }
    }
}

impl Instance {
    pub fn acquire(paths: &[PathBuf], secondary: bool) -> Option<Self> {
        if secondary {
            return Some(Self(null_mut()));
        }
        let name = wide(&format!("Local\\InkdownRust.{:016x}", *PROFILE));
        let guard = unsafe {
            let h = CreateMutexW(null(), 0, name.as_ptr());
            if h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
                return Some(Self(h));
            }
            Self(h)
        };
        let files: Vec<_> = paths
            .iter()
            .filter_map(|p| std::path::absolute(p).ok())
            .map(|p| PathBuf::from(workspace::display(&p)))
            .collect();
        if files.len() != paths.len() || files.len() > 64 || !files.iter().all(|p| valid(p)) {
            return Some(guard);
        }
        let Ok(bytes) = serde_json::to_vec(&(*PROFILE, &files)) else {
            return Some(guard);
        };
        if bytes.len() > 256 * 1024 {
            return Some(guard);
        }
        let mut target = first_window();
        // Cover two Explorer activations racing the primary's CreateWindow.
        for _ in 0..32 {
            if !target.is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
            target = first_window();
        }
        if target.is_null() {
            return Some(guard);
        }
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(target, &mut pid);
            if pid != 0 && IsWindowVisible(target) != 0 {
                AllowSetForegroundWindow(pid);
            }
            let data = COPYDATASTRUCT {
                dwData: KIND,
                cbData: bytes.len() as u32,
                lpData: bytes.as_ptr().cast_mut().cast(),
            };
            let mut acknowledged = 0;
            if SendMessageTimeoutW(
                target,
                WM_COPYDATA,
                0,
                (&data as *const COPYDATASTRUCT) as isize,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                2000,
                &mut acknowledged,
            ) != 0
                && acknowledged == 1
            {
                return None;
            }
        }
        Some(guard)
    }
    pub fn register(&self, h: HWND) {
        if !self.0.is_null() {
            unsafe {
                SetPropW(h, wide(PROP).as_ptr(), *PROFILE as HANDLE);
            }
        }
    }
}
pub unsafe fn receive(h: HWND, l: isize) -> isize {
    if l == 0 {
        return 0;
    }
    unsafe {
        let packet = &*(l as *const COPYDATASTRUCT);
        if packet.dwData != KIND || packet.cbData > 256 * 1024 || packet.lpData.is_null() {
            return 0;
        }
        let bytes = std::slice::from_raw_parts(packet.lpData.cast::<u8>(), packet.cbData as usize);
        let Some(paths) = decode(bytes) else {
            return 0;
        };
        PENDING.with(|queue| {
            let mut q = queue.borrow_mut();
            if q.len() >= 32 {
                return 0;
            }
            q.push_back(paths);
            PostMessageW(h, OPEN, 0, 0);
            1
        })
    }
}
impl App {
    pub fn take_open_request(&mut self) {
        let Some(paths) = PENDING.with(|q| q.borrow_mut().pop_front()) else {
            return;
        };
        for p in paths {
            self.open(&p);
        }
        unsafe {
            if IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_RESTORE);
            }
            if IsWindowVisible(self.hwnd) != 0 {
                SetForegroundWindow(self.hwnd);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forwarded_files_are_local_and_profile_bound() {
        let msg = |p: &str| serde_json::to_vec(&(*PROFILE, [p])).unwrap();
        assert!(decode(&msg(r"E:\文档\例子.md")).is_some());
        for p in [
            r"\\server\share\foo.md",
            r"E:\foo.exe",
            r"E:\foo.md:more.md",
            "foo.md",
            "https://example.org/test.md",
        ] {
            assert!(decode(&msg(p)).is_none(), "{p}");
        }
        assert!(decode(br#"[0,[]]"#).is_none());
    }
}
