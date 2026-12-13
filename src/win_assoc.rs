//! Per-user Windows Explorer file association registration for `.calc` worksheets.

use std::path::Path;

#[cfg(target_os = "windows")]
mod imp {
    use super::Path;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    type HKEY = isize;
    const HKEY_CURRENT_USER: HKEY = -2147483647i32 as isize; // 0x80000001
    const KEY_READ: u32 = 0x20019;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0x0000;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: HKEY,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const core::ffi::c_void,
            phk_result: *mut HKEY,
            lpdw_disposition: *mut u32,
        ) -> i32;

        fn RegOpenKeyExW(
            hkey: HKEY,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut HKEY,
        ) -> i32;

        fn RegSetValueExW(
            hkey: HKEY,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;

        fn RegQueryValueExW(
            hkey: HKEY,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;

        fn RegCloseKey(hkey: HKEY) -> i32;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(
            w_event_id: i32,
            u_flags: u32,
            dw_item1: *const core::ffi::c_void,
            dw_item2: *const core::ffi::c_void,
        );
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(subkey: &str, value_name: Option<&str>) -> Option<String> {
        let sub_w = to_wide(subkey);
        let mut hkey: HKEY = 0;
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub_w.as_ptr(), 0, KEY_READ, &mut hkey) };
        if rc != 0 {
            return None;
        }
        let val_w = value_name.map(to_wide);
        let val_ptr = val_w.as_ref().map_or(null(), |v| v.as_ptr());
        let mut reg_type: u32 = 0;
        let mut bytes: u32 = 0;
        let rc = unsafe { RegQueryValueExW(hkey, val_ptr, null_mut(), &mut reg_type, null_mut(), &mut bytes) };
        if rc != 0 || reg_type != REG_SZ || bytes < 2 {
            unsafe { RegCloseKey(hkey) };
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize + 1) / 2];
        let mut actual_bytes = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegQueryValueExW(hkey, val_ptr, null_mut(), &mut reg_type, buf.as_mut_ptr() as *mut u8, &mut actual_bytes)
        };
        unsafe { RegCloseKey(hkey) };
        if rc != 0 {
            return None;
        }
        let units = (actual_bytes as usize / 2).min(buf.len());
        let trimmed = buf[..units].split(|&c| c == 0).next().unwrap_or(&[]);
        Some(String::from_utf16_lossy(trimmed))
    }

    fn write_reg_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
        let sub_w = to_wide(subkey);
        let mut hkey: HKEY = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &mut hkey,
                null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("RegCreateKeyExW({subkey}) failed with code {rc}"));
        }
        let val_w = value_name.map(to_wide);
        let val_ptr = val_w.as_ref().map_or(null(), |v| v.as_ptr());
        let data_w = to_wide(data);
        let cb_data = (data_w.len() * 2) as u32;
        let rc = unsafe { RegSetValueExW(hkey, val_ptr, 0, REG_SZ, data_w.as_ptr() as *const u8, cb_data) };
        unsafe { RegCloseKey(hkey) };
        if rc != 0 {
            return Err(format!("RegSetValueExW({subkey}) failed with code {rc}"));
        }
        Ok(())
    }

    fn register_for_exe(exe: &Path) -> Result<(), String> {
        let exe_str = exe.to_string_lossy();
        let open_cmd = format!("\"{exe_str}\" \"%1\"");
        let doc_icon = format!("\"{exe_str}\",1");

        write_reg_sz(r"Software\Classes\.calc", None, "CalcNote.Document")?;
        write_reg_sz(r"Software\Classes\.calc\OpenWithProgids", Some("CalcNote.Document"), "")?;
        write_reg_sz(r"Software\Classes\CalcNote.Document", None, "CalcNote Worksheet")?;
        write_reg_sz(r"Software\Classes\CalcNote.Document\DefaultIcon", None, &doc_icon)?;
        write_reg_sz(r"Software\Classes\CalcNote.Document\shell\open\command", None, &open_cmd)?;
        write_reg_sz(r"Software\Classes\Applications\calcnote.exe\shell\open\command", None, &open_cmd)?;
        for ext in [".calc", ".xmcd", ".mcdx", ".sm"] {
            write_reg_sz(r"Software\Classes\Applications\calcnote.exe\SupportedTypes", Some(ext), "")?;
        }

        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null(), null());
        }
        Ok(())
    }

    pub fn ensure_registered() -> Result<bool, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe_str = exe.to_string_lossy();
        let expected_cmd = format!("\"{exe_str}\" \"%1\"");
        let expected_icon = format!("\"{exe_str}\",1");

        let cur_cmd = read_reg_sz(r"Software\Classes\CalcNote.Document\shell\open\command", None);
        let cur_icon = read_reg_sz(r"Software\Classes\CalcNote.Document\DefaultIcon", None);
        let cur_ext = read_reg_sz(r"Software\Classes\.calc", None);
        if cur_cmd.as_deref() == Some(expected_cmd.as_str())
            && cur_icon.as_deref() == Some(expected_icon.as_str())
            && cur_ext.as_deref() == Some("CalcNote.Document")
        {
            return Ok(false);
        }

        register_for_exe(&exe)?;
        Ok(true)
    }

    pub fn register_now() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        register_for_exe(&exe)
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub fn ensure_registered() -> Result<bool, String> {
        Ok(false)
    }

    pub fn register_now() -> Result<(), String> {
        Ok(())
    }
}

pub fn ensure_registered() -> Result<bool, String> {
    imp::ensure_registered()
}

pub fn register_now() -> Result<(), String> {
    imp::register_now()
}
