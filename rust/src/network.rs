//! Public GET requests only. Keep credentials, cookies and arbitrary redirects out of document loads.
use super::*;
use std::ffi::c_void;
use windows_sys::Win32::Networking::WinHttp::*;

const MIB: usize = 1024 * 1024;
const ASSET_PREFIX: &str = "https://github.com/IoT-Joker/inkdown/releases/download/";

pub fn releases() -> Option<Vec<u8>> {
    fetch(
        "api.github.com",
        "/repos/IoT-Joker/inkdown/releases?per_page=50",
        4 * MIB,
        false,
        15,
        Instant::now(),
    )
}
pub fn installer(url: &str, size: usize) -> Option<Vec<u8>> {
    url.strip_prefix(ASSET_PREFIX)?;
    let (_, path) = split_https(url)?;
    fetch("github.com", path, size, true, 120, Instant::now())
}
fn split_https(url: &str) -> Option<(&str, &str)> {
    if url.len() > 8192 || url.chars().any(|c| c.is_control() || c == '\\') {
        return None;
    }
    let url = url.strip_prefix("https://")?;
    let (host, path) = url.split_at(url.find('/')?);
    Some((host, path.split('#').next()?))
}
pub fn image_source(url: &str) -> Option<(&str, &str)> {
    let (host, path) = split_https(url)?;
    matches!(
        host,
        "raw.githubusercontent.com"
            | "github.com"
            | "user-images.githubusercontent.com"
            | "private-user-images.githubusercontent.com"
            | "avatars.githubusercontent.com"
            | "camo.githubusercontent.com"
            | "images.unsplash.com"
            | "upload.wikimedia.org"
            | "i.imgur.com"
            | "img.shields.io"
            | "cdn.jsdelivr.net"
            | "i.postimg.cc"
            | "pic1.zhimg.com"
            | "pic2.zhimg.com"
            | "pic3.zhimg.com"
            | "pic4.zhimg.com"
    )
    .then_some((host, path))
}
pub fn image(url: &str) -> Option<Vec<u8>> {
    let (host, path) = image_source(url)?;
    fetch(host, path, 12 * MIB, false, 15, Instant::now())
}
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then(|| Self(raw))
    }
}
fn fetch(
    host: &str,
    path: &str,
    limit: usize,
    allow_asset_redirect: bool,
    seconds: u64,
    start: Instant,
) -> Option<Vec<u8>> {
    unsafe {
        let ua = wide(concat!("Inkdown-Rust/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(s.0, 4000, 5000, 5000, 7000) == 0 {
            return None;
        }
        let c = Handle::new(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
        let r = Handle::new(WinHttpOpenRequest(
            c.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disabled =
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(
            r.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disabled as *const u32).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(r.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(r.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut len = 4;
        if WinHttpQueryHeaders(
            r.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut len,
            null_mut(),
        ) == 0
        {
            return None;
        }
        if allow_asset_redirect && matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut location = [0u16; 8192];
            let mut size = size_of_val(&location) as u32;
            if WinHttpQueryHeaders(
                r.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                location.as_mut_ptr().cast(),
                &mut size,
                null_mut(),
            ) == 0
            {
                return None;
            }
            let url = String::from_utf16(&location[..size as usize / 2]).ok()?;
            let (cdn, resource) = split_https(&url)?;
            if !matches!(
                cdn,
                "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
            ) {
                return None;
            }
            return fetch(cdn, resource, limit, false, seconds, start);
        }
        if status != 200 {
            return None;
        }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16384];
        while start.elapsed().as_secs() < seconds {
            let mut n = 0;
            if WinHttpReadData(r.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return Some(bytes);
            }
            if n as usize > limit - bytes.len() {
                return None;
            }
            bytes.extend_from_slice(&buf[..n as usize]);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn images_confined_to_public_hosts() {
        assert_eq!(
            image_source("https://raw.githubusercontent.com/team/demo/image.png?size=1#anchor"),
            Some(("raw.githubusercontent.com", "/team/demo/image.png?size=1"))
        );
        for url in [
            "http://github.com/x",
            "https://github.com:443/a",
            "https://localhost/a",
            "https://github.com@127.0.0.1/a",
            "https://github.com.evil.example/a",
            "https://github.com/a\r\nHeader: 0",
            "https://github.com/\\x",
        ] {
            assert_eq!(image_source(url), None);
        }
    }
}
