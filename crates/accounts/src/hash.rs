// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hashing a password for the daemon, which never gets it in clear.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_ulong, c_void},
    ptr,
};

#[link(name = "crypt")]
unsafe extern "C" {
    fn crypt_gensalt_ra(
        prefix: *const c_char,
        count: c_ulong,
        random_bytes: *const c_char,
        nrbytes: c_int,
    ) -> *mut c_char;
    fn crypt_ra(
        phrase: *const c_char,
        setting: *const c_char,
        data: *mut *mut c_void,
        size: *mut c_int,
    ) -> *mut c_char;
}

unsafe extern "C" {
    fn free(pointer: *mut c_void);
}

/// Overwrites memory in a way the compiler does not remove
fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        // Safety: it is a reference
        unsafe { ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// Hashes a password with the strongest method of libxcrypt and a random salt,
/// as `crypt(3)` does. None if it cannot be hashed.
pub fn hash_password(password: &str) -> Option<String> {
    let mut clear = CString::new(password).ok()?.into_bytes_with_nul();
    // Safety: the arguments are what the functions document. A null prefix and
    // no random bytes select the strongest method and a random salt, `data` is
    // allocated by crypt_ra and freed here, and the strings are terminated.
    let hashed = unsafe {
        let setting = crypt_gensalt_ra(ptr::null(), 0, ptr::null(), 0);
        if setting.is_null() {
            wipe(&mut clear);
            return None;
        }
        let mut data: *mut c_void = ptr::null_mut();
        let mut size: c_int = 0;
        let hash = crypt_ra(clear.as_ptr().cast(), setting, &mut data, &mut size);
        // It reports failures with a null pointer or a string starting with '*'
        let hashed = (!hash.is_null() && *hash != b'*' as c_char)
            .then(|| CStr::from_ptr(hash).to_string_lossy().into_owned());
        if !data.is_null() {
            if let Ok(size) = usize::try_from(size) {
                wipe(std::slice::from_raw_parts_mut(data.cast(), size));
            }
            free(data);
        }
        free(setting.cast());
        hashed
    };
    wipe(&mut clear);
    hashed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hashes `password` with the setting of an earlier hash, as login does
    fn check(password: &str, hash: &str) -> bool {
        let (clear, setting) = (CString::new(password).unwrap(), CString::new(hash).unwrap());
        unsafe {
            let mut data: *mut c_void = ptr::null_mut();
            let mut size: c_int = 0;
            let again = crypt_ra(clear.as_ptr(), setting.as_ptr(), &mut data, &mut size);
            let same = !again.is_null() && CStr::from_ptr(again) == setting.as_c_str();
            free(data);
            same
        }
    }

    #[test]
    fn a_password_is_hashed_with_a_salt() {
        let hash = hash_password("secret").unwrap();
        assert_ne!(hash, "secret");
        assert!(hash.starts_with('$'), "{hash}");
        assert!(check("secret", &hash));
        assert!(!check("Secret", &hash));
        // The salt is random
        assert_ne!(hash_password("secret").unwrap(), hash);
    }

    #[test]
    fn a_password_with_a_nul_cannot_be_hashed() {
        assert_eq!(hash_password("se\0cret"), None);
    }
}
