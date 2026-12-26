use crate::model::DiskInfo;
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, MessageBoxW,
    MB_ICONERROR, MB_OK, SW_HIDE, SW_SHOWNORMAL,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ProcInfo {
    pub name: String,
    pub pid: u32,
    pub has_window: bool,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn disk_info() -> DiskInfo {
    let root = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let root_w = wide(&format!("{root}\\"));
    let mut free_to_caller: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            root_w.as_ptr(),
            &mut free_to_caller,
            &mut total,
            &mut free,
        )
    };
    if ok == 0 {
        return DiskInfo {
            drive: root,
            total_bytes: 0,
            free_bytes: 0,
        };
    }
    DiskInfo {
        drive: root,
        total_bytes: total,
        free_bytes: free_to_caller,
    }
}

pub fn disk_info_for(path: &Path) -> DiskInfo {
    let drive = path
        .components()
        .next()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .filter(|s| s.len() == 2 && s.ends_with(':'))
        .unwrap_or_else(|| std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string()));
    let root_w = wide(&format!("{drive}\\"));
    let mut free_to_caller: u64 = 0;
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            root_w.as_ptr(),
            &mut free_to_caller,
            &mut total,
            &mut free,
        )
    };
    if ok == 0 {
        return DiskInfo {
            drive,
            total_bytes: 0,
            free_bytes: 0,
        };
    }
    DiskInfo {
        drive,
        total_bytes: total,
        free_bytes: free_to_caller,
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: windows_sys::Win32::Foundation::LPARAM) -> i32 {
    let set = unsafe { &mut *(lparam as *mut HashSet<u32>) };
    unsafe {
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                set.insert(pid);
            }
        }
    }
    1
}

fn visible_window_pids() -> HashSet<u32> {
    let mut set: HashSet<u32> = HashSet::new();
    unsafe {
        EnumWindows(
            Some(enum_proc),
            &mut set as *mut HashSet<u32> as windows_sys::Win32::Foundation::LPARAM,
        );
    }
    set
}

/// List running processes via `tasklist` (one call, no external crates).
pub fn list_processes() -> Vec<ProcInfo> {
    let visible = visible_window_pids();
    let out = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut procs = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("INFO:") {
            continue;
        }
        let Some(rest) = line.strip_prefix('"') else {
            continue;
        };
        let parts: Vec<&str> = rest.split("\",\"").collect();
        if parts.len() < 2 {
            continue;
        }
        let name = parts[0]
            .trim()
            .trim_end_matches(".exe")
            .to_ascii_lowercase();
        let Ok(pid) = parts[1].trim().parse::<u32>() else {
            continue;
        };
        procs.push(ProcInfo {
            name,
            pid,
            has_window: visible.contains(&pid),
        });
    }
    procs
}

pub fn kill_pids(pids: &[u32]) {
    for pid in pids {
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
}

pub fn shell_execute_runas(file: &Path, params: &str, show: bool) -> Result<(), String> {
    let file_w = wide(&file.to_string_lossy());
    let verb_w = wide("runas");
    let params_w = wide(params);
    let dir_w = file
        .parent()
        .map(|d| wide(&d.to_string_lossy()))
        .unwrap_or_else(|| wide(""));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_w.as_ptr(),
            dir_w.as_ptr(),
            if show { SW_SHOWNORMAL } else { SW_HIDE },
        )
    };
    let val = r as isize;
    if val <= 32 {
        Err(format!("UAC 已取消或无法启动管理员进程 (ShellExecuteW={val})"))
    } else {
        Ok(())
    }
}

pub fn message_box(title: &str, text: &str) {
    let title_w = wide(title);
    let text_w = wide(text);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
