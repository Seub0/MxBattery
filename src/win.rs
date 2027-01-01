//! Petits outils Windows : textes, heure, registre.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_wide(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// Copie un texte dans un champ de taille fixe, coupé proprement s'il dépasse.
pub fn copy_wide(field: &mut [u16], s: &str) {
    field.fill(0);
    let mut i = 0;
    for c in s.chars() {
        let n = c.len_utf16();
        if i + n >= field.len() {
            break;
        }
        c.encode_utf16(&mut field[i..]);
        i += n;
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn local(unix: u64) -> SYSTEMTIME {
    unsafe {
        let ticks = (unix + 11_644_473_600) * 10_000_000;
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let (mut utc, mut local) = (std::mem::zeroed(), std::mem::zeroed());
        FileTimeToSystemTime(&ft, &mut utc);
        SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local);
        local
    }
}

/// Heure locale, avec le jour si ce n'est pas aujourd'hui : « 14:05 » ou « 30/12 14:05 ».
pub fn short_time(unix: u64) -> String {
    let (t, now) = (local(unix), local(unix_now()));
    let time = format!("{:02}:{:02}", t.wHour, t.wMinute);
    if (t.wDay, t.wMonth, t.wYear) == (now.wDay, now.wMonth, now.wYear) {
        time
    } else {
        format!("{:02}/{:02} {time}", t.wDay, t.wMonth)
    }
}

/// Lecture et écriture dans HKEY_CURRENT_USER (HKEY_LOCAL_MACHINE en lecture seule).
pub mod reg {
    use super::*;

    pub fn text_in(root: HKEY, key: &str, name: &str) -> Option<String> {
        let (key, name) = (wide(key), wide(name));
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
        let e = unsafe {
            RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, null_mut(), buf.as_mut_ptr().cast(), &mut size)
        };
        (e == ERROR_SUCCESS).then(|| from_wide(&buf))
    }

    pub fn text(key: &str, name: &str) -> Option<String> {
        text_in(HKEY_CURRENT_USER, key, name)
    }

    pub fn number(key: &str, name: &str) -> Option<u32> {
        let (key, name) = (wide(key), wide(name));
        let (mut value, mut size) = (0u32, 4u32);
        let p = (&raw mut value).cast();
        let e = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), p, &mut size)
        };
        (e == ERROR_SUCCESS).then_some(value)
    }

    fn set(key: &str, name: &str, kind: REG_VALUE_TYPE, data: *const core::ffi::c_void, size: usize) -> bool {
        let (key, name) = (wide(key), wide(name));
        let e = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), kind, data, size as u32) };
        e == ERROR_SUCCESS
    }

    pub fn set_text(key: &str, name: &str, value: &str) -> bool {
        let v = wide(value);
        set(key, name, REG_SZ, v.as_ptr().cast(), v.len() * 2)
    }

    pub fn set_number(key: &str, name: &str, value: u32) -> bool {
        set(key, name, REG_DWORD, (&raw const value).cast(), 4)
    }

    pub fn remove(key: &str, name: &str) -> bool {
        let (key, name) = (wide(key), wide(name));
        let e = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        e == ERROR_SUCCESS || e == ERROR_FILE_NOT_FOUND
    }

    pub fn subkeys(key: &str) -> Vec<String> {
        let mut list = Vec::new();
        unsafe {
            let mut h = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, KEY_READ, &mut h) != ERROR_SUCCESS {
                return list;
            }
            for i in 0.. {
                let mut name = [0u16; 256];
                let mut len = name.len() as u32;
                let none = null_mut();
                if RegEnumKeyExW(h, i, name.as_mut_ptr(), &mut len, null(), null_mut(), none, null_mut()) != ERROR_SUCCESS {
                    break;
                }
                list.push(from_wide(&name));
            }
            RegCloseKey(h);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_fields() {
        let mut f = [1u16; 6];
        copy_wide(&mut f, "abcdefgh");
        assert_eq!(from_wide(&f), "abcde");
        copy_wide(&mut f, "abcd😀"); // un caractère sur deux unités n'est pas coupé en deux
        assert_eq!(from_wide(&f), "abcd");
        copy_wide(&mut f, "ok");
        assert_eq!(f, [111, 107, 0, 0, 0, 0]);
    }

    #[test]
    fn registry() {
        let key = r"Software\MxBattery-test";
        assert!(reg::set_text(key, "T", "é") && reg::set_number(key, "N", 15));
        assert_eq!((reg::text(key, "T").as_deref(), reg::number(key, "N")), (Some("é"), Some(15)));
        assert!(reg::remove(key, "T") && reg::remove(key, "T") && reg::remove(key, "N"));
        assert_eq!((reg::text(key, "T"), reg::number(key, "N")), (None, None));
    }

    #[test]
    fn times() {
        assert_eq!(short_time(unix_now()).len(), 5);
        assert_eq!(short_time(unix_now() - 3 * 86_400).len(), 11);
    }
}
