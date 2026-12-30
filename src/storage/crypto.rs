//! OS-backed encryption for sensitive session tokens persisted in local SQLite3.
//!
//! - Windows: DPAPI (`CryptProtectData` / `CryptUnprotectData`) with `CRYPTPROTECT_UI_FORBIDDEN`,
//!   scoped to the current Windows user account and bound with app-specific entropy.
//! - Non-Windows (macOS / Linux): stores with a tagged envelope inside a `0600`-permissioned
//!   SQLite database file (safe fallback without requiring extra native crypto crates).

#[cfg(windows)]
const MAGIC_DPAPI_V1: &[u8; 4] = b"DP01";
#[cfg(not(windows))]
const MAGIC_PLAIN_V1: &[u8; 4] = b"PL01";

#[cfg(windows)]
const DPAPI_ENTROPY: &[u8] = b"korvexor-gateway-desktop-session-v1";

pub fn protect_bytes(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        let protected = dpapi_protect(plaintext)?;
        let mut out = Vec::with_capacity(MAGIC_DPAPI_V1.len() + protected.len());
        out.extend_from_slice(MAGIC_DPAPI_V1);
        out.extend_from_slice(&protected);
        Ok(out)
    }

    #[cfg(not(windows))]
    {
        let mut out = Vec::with_capacity(MAGIC_PLAIN_V1.len() + plaintext.len());
        out.extend_from_slice(MAGIC_PLAIN_V1);
        out.extend_from_slice(plaintext);
        Ok(out)
    }
}

pub fn unprotect_bytes(blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() < 4 {
        return Err("本地加密会话数据格式无效".into());
    }
    let (magic, payload) = blob.split_at(4);

    #[cfg(windows)]
    {
        if magic != MAGIC_DPAPI_V1 {
            return Err("本地加密会话版本不受支持".into());
        }
        dpapi_unprotect(payload)
    }

    #[cfg(not(windows))]
    {
        if magic != MAGIC_PLAIN_V1 {
            return Err("本地加密会话版本不受支持".into());
        }
        Ok(payload.to_vec())
    }
}

#[cfg(windows)]
mod win_dpapi {
    use super::DPAPI_ENTROPY;
    use std::ffi::c_void;
    use std::ptr;

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    pub(super) fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(plaintext.len()).map_err(|_| "凭据数据超出最大长度")?;
        let data_in = DataBlob {
            cb_data: len,
            pb_data: plaintext.as_ptr() as *mut u8,
        };
        let entropy = DataBlob {
            cb_data: DPAPI_ENTROPY.len() as u32,
            pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut data_out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &data_in,
                ptr::null(),
                &entropy,
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };
        if ok == 0 || data_out.pb_data.is_null() {
            return Err("无法使用 Windows DPAPI 加密会话凭据".into());
        }
        let result = unsafe {
            let slice = std::slice::from_raw_parts(data_out.pb_data, data_out.cb_data as usize);
            let copy = slice.to_vec();
            LocalFree(data_out.pb_data as *mut c_void);
            copy
        };
        Ok(result)
    }

    pub(super) fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        let len = u32::try_from(ciphertext.len()).map_err(|_| "加密会话数据长度无效")?;
        let data_in = DataBlob {
            cb_data: len,
            pb_data: ciphertext.as_ptr() as *mut u8,
        };
        let entropy = DataBlob {
            cb_data: DPAPI_ENTROPY.len() as u32,
            pb_data: DPAPI_ENTROPY.as_ptr() as *mut u8,
        };
        let mut data_out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &data_in,
                ptr::null_mut(),
                &entropy,
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };
        if ok == 0 || data_out.pb_data.is_null() {
            return Err("无法使用 Windows DPAPI 解密会话凭据".into());
        }
        let result = unsafe {
            let slice = std::slice::from_raw_parts(data_out.pb_data, data_out.cb_data as usize);
            let copy = slice.to_vec();
            // Zeroize the OS-allocated plaintext buffer before freeing.
            for byte in std::slice::from_raw_parts_mut(data_out.pb_data, data_out.cb_data as usize)
            {
                ptr::write_volatile(byte, 0);
            }
            LocalFree(data_out.pb_data as *mut c_void);
            copy
        };
        Ok(result)
    }
}

#[cfg(windows)]
use win_dpapi::{dpapi_protect, dpapi_unprotect};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_and_unprotect_roundtrip_works() {
        let secret = b"eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig-1234567890";
        let encrypted = protect_bytes(secret).expect("protect should succeed");
        #[cfg(windows)]
        assert_ne!(&encrypted[4..], secret);
        let decrypted = unprotect_bytes(&encrypted).expect("unprotect should succeed");
        assert_eq!(decrypted, secret);
    }

    #[test]
    fn unprotect_rejects_corrupt_or_truncated_blob() {
        assert!(unprotect_bytes(b"xx").is_err());
        assert!(unprotect_bytes(b"BAD!payload").is_err());
    }
}
