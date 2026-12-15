//! Optional Explorer “New > Markdown” integration, scoped to the current
//! user. Never change the associated editor or take over another program's
//! creation command. Only explicit user actions call update().
use super::*;
use std::io;
use windows_sys::Win32::System::Registry::*;

const PATH: &str = r"Software\Classes\.md\ShellNew";
const OWNER: &str = "InkdownCreated";
const BETA_OWNER: &str = "InkdownRustCreated";
const METHODS: [&str; 4] = ["NullFile", "FileName", "Command", "Data"];

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn check(rc: u32) -> io::Result<()> {
    if rc == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc as i32))
    }
}
impl Key {
    fn read(root: HKEY, sub: &str) -> io::Result<Option<Self>> {
        let mut key = null_mut();
        let err = unsafe { RegOpenKeyExW(root, wide(sub).as_ptr(), 0, KEY_READ, &mut key) };
        if err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND {
            return Ok(None);
        }
        check(err)?;
        Ok(Some(Self(key)))
    }
    fn edit(create: bool) -> io::Result<Self> {
        let mut key = null_mut();
        let rc = unsafe {
            if create {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(PATH).as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_READ | KEY_SET_VALUE,
                    null(),
                    &mut key,
                    null_mut(),
                )
            } else {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    wide(PATH).as_ptr(),
                    0,
                    KEY_READ | KEY_SET_VALUE,
                    &mut key,
                )
            }
        };
        check(rc)?;
        Ok(Self(key))
    }
    fn data(&self, name: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        let name = wide(name);
        let mut kind = 0;
        let mut len = 0;
        let rc = unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                null(),
                &mut kind,
                null_mut(),
                &mut len,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(rc)?;
        if len > 65536 {
            return Err(io::Error::other("异常的注册表数据长度"));
        }
        let mut data = vec![0u8; len as usize];
        check(unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut len,
            )
        })?;
        data.truncate(len as usize);
        Ok(Some((kind, data)))
    }
    fn owned(&self) -> io::Result<bool> {
        Ok(
            (self.data(OWNER)? == Some((REG_DWORD, 1u32.to_le_bytes().to_vec()))
                || self.data(BETA_OWNER)? == Some((REG_DWORD, 1u32.to_le_bytes().to_vec())))
                && self.data("NullFile")? == Some((REG_SZ, vec![0, 0])),
        )
    }
    fn contains_method(&self) -> io::Result<bool> {
        for name in METHODS {
            if self.data(name)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn has_method(&self, sub: &str) -> io::Result<bool> {
        if let Some(key) = Self::read(self.0, sub)? {
            key.contains_method()
        } else {
            Ok(false)
        }
    }
    fn external(&self) -> io::Result<bool> {
        if self.has_method("ShellNew")? {
            return Ok(true);
        }
        for i in 0..256 {
            let mut name = [0u16; 256];
            let mut len = 256;
            let rc = unsafe {
                RegEnumKeyExW(
                    self.0,
                    i,
                    name.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if rc == ERROR_NO_MORE_ITEMS {
                return Ok(false);
            }
            check(rc)?;
            let name = String::from_utf16_lossy(&name[..len as usize]);
            if self.has_method(&format!(r"{name}\ShellNew"))? {
                return Ok(true);
            }
        }
        Ok(true)
    }
    fn associated(&self) -> io::Result<bool> {
        let Some((REG_SZ, raw)) = self.data("")? else {
            return Ok(false);
        };
        let units: Vec<_> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| u16::from_le_bytes(*v))
            .take_while(|&x| x != 0)
            .collect();
        let name = String::from_utf16_lossy(&units);
        Ok(!name.is_empty()
            && !name.contains('\\')
            && Self::read(HKEY_CLASSES_ROOT, &name)?.is_some())
    }
    fn put(&self, name: &str, kind: u32, data: &[u8]) -> io::Result<()> {
        check(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                kind,
                data.as_ptr(),
                data.len() as u32,
            )
        })
    }
    fn remove(&self, name: &str) -> io::Result<()> {
        check(unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) })
    }
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Status {
    On,
    Off,
    Other,
    NoType,
}
fn classify(ours: bool, other: bool, associated: bool) -> Status {
    if other {
        Status::Other
    } else if ours {
        Status::On
    } else if associated {
        Status::Off
    } else {
        Status::NoType
    }
}
fn status() -> io::Result<Status> {
    if let Some(key) = Key::read(HKEY_CURRENT_USER, PATH)?
        && key.owned()?
    {
        for name in &METHODS[1..] {
            if key.data(name)?.is_some() {
                return Ok(Status::Other);
            }
        }
        return Ok(Status::On);
    }
    let Some(key) = Key::read(HKEY_CLASSES_ROOT, ".md")? else {
        return Ok(Status::NoType);
    };
    Ok(classify(false, key.external()?, key.associated()?))
}
fn update(enable: bool) -> io::Result<()> {
    match (status()?, enable) {
        (Status::Off, true) => {
            let k = Key::edit(true)?;
            if k.contains_method()? || k.data(OWNER)?.is_some() || k.data(BETA_OWNER)?.is_some() {
                return Err(io::Error::other("设置已发生变化"));
            }
            k.put(OWNER, REG_DWORD, &1u32.to_le_bytes())?;
            if let Err(e) = k.put("NullFile", REG_SZ, &[0, 0]) {
                let _ = k.remove(OWNER);
                return Err(e);
            }
        }
        (Status::On, false) => {
            let k = Key::edit(false)?;
            if !k.owned()? {
                return Err(io::Error::other("该设置不属于 Inkdown"));
            }
            k.remove("NullFile")?;
            for owner in [OWNER, BETA_OWNER] {
                if k.data(owner)? == Some((REG_DWORD, 1u32.to_le_bytes().to_vec())) {
                    k.remove(owner)?;
                }
            }
        }
        _ => return Err(io::Error::other("请重新检查当前文件关联")),
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null());
    }
    Ok(())
}
pub fn configure(owner: HWND, en: bool) {
    let tr = |a, b| if en { b } else { a };
    let state = match status() {
        Ok(s) => s,
        Err(e) => {
            alert(owner, &e.to_string(), MB_ICONWARNING);
            return;
        }
    };
    let msg = match state {
        Status::On => tr(
            "从资源管理器的「新建」菜单中移除 Inkdown 创建的 Markdown 项？",
            "Remove the Markdown entry created by Inkdown from Explorer’s New menu?",
        ),
        Status::Off => tr(
            "在资源管理器的「新建」菜单中添加 Markdown 文档？\n\n仅对当前用户生效，保留默认打开程序。",
            "Add Markdown to Explorer’s New menu for this user? Your default app will be preserved.",
        ),
        Status::Other => tr(
            "其他程序已提供 Markdown 新建菜单。已保留原设置。",
            "Another application manages this entry. Its settings have been preserved.",
        ),
        Status::NoType => tr(
            "请先在 Windows 中为 .md 文件选择默认打开程序。",
            "Choose a default app for .md files in Windows first.",
        ),
    };
    if matches!(state, Status::Other | Status::NoType) {
        alert(owner, msg, MB_ICONINFORMATION);
        return;
    }
    if alert(owner, msg, MB_ICONQUESTION | MB_YESNO) != IDYES {
        return;
    }
    if let Err(e) = update(state == Status::Off) {
        alert(owner, &e.to_string(), MB_ICONWARNING);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership_never_claims_foreign_registration() {
        assert_eq!(classify(false, true, true), Status::Other);
        assert_eq!(classify(true, true, true), Status::Other);
        assert_eq!(classify(false, false, true), Status::Off);
        assert_eq!(classify(true, false, false), Status::On);
        assert_eq!(classify(false, false, false), Status::NoType);
    }
}
