//! Navigate only the standard address control. The file-name control lives outside
//! the Address Band Root and is never a candidate, even in a very small dialog.
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

fn descendants(parent: HWND) -> Vec<HWND> {
    unsafe extern "system" fn each(child: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumChildWindows calls this synchronously with the local vector below.
        unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(child);
        BOOL(1)
    }
    let mut children = Vec::new();
    let _ = unsafe {
        EnumChildWindows(
            Some(parent),
            Some(each),
            LPARAM((&raw mut children) as isize),
        )
    };
    children
}

fn has_class(hwnd: HWND, name: &str) -> bool {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    class[..n].iter().copied().eq(name.encode_utf16())
}

fn address_edit(band: HWND) -> Option<HWND> {
    descendants(band).into_iter().find(|&h| {
        has_class(h, "Edit")
            && unsafe { IsWindowVisible(h).as_bool() }
            && unsafe { GetDlgCtrlID(h) } == 41477
    })
}

fn activate_address(band: HWND) -> Option<HWND> {
    if let Some(edit) = address_edit(band) {
        return Some(edit);
    }
    let crumb = descendants(band)
        .into_iter()
        .find(|&h| has_class(h, "Breadcrumb Parent"))?;
    let toolbar = descendants(crumb)
        .into_iter()
        .find(|&h| has_class(h, "ToolbarWindow32"))?;
    let mut rect = RECT::default();
    unsafe { GetClientRect(toolbar, &raw mut rect).ok()? };
    if rect.right < 32 || rect.bottom < 8 {
        return None;
    }
    // The trailing padding switches the breadcrumb into its editable address mode.
    let point = LPARAM((((rect.bottom / 2) << 16) | (rect.right - 4)) as isize);
    for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        unsafe {
            PostMessageW(
                Some(toolbar),
                message,
                WPARAM(usize::from(message == WM_LBUTTONDOWN)),
                point,
            )
            .ok()?
        };
    }
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(15));
        if let Some(edit) = address_edit(band) {
            return Some(edit);
        }
    }
    None
}

pub(super) fn navigate(dialog: HWND, path: &Path) -> bool {
    if !path.is_absolute() || !path.is_dir() || !super::is_save_dialog(dialog) {
        return false;
    }
    let Some(band) = descendants(dialog)
        .into_iter()
        .find(|&h| has_class(h, "Address Band Root"))
    else {
        return false;
    };
    let Some(edit) = activate_address(band) else {
        return false;
    };
    if !unsafe { IsChild(dialog, edit).as_bool() } || unsafe { GetForegroundWindow() } != dialog {
        return false;
    }
    let mut wide = super::super::os_str_to_wide(path.as_os_str());
    wide.push(0);
    let mut written = 0usize;
    // WM_SETTEXT is marshalled by Windows. A failed write must never submit the old address.
    let sent = unsafe {
        SendMessageTimeoutW(
            edit,
            WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            350,
            Some(&raw mut written),
        )
    };
    if sent.0 == 0 || written == 0 || address_edit(band) != Some(edit) {
        return false;
    }
    unsafe {
        PostMessageW(Some(edit), WM_KEYDOWN, WPARAM(13), LPARAM(1)).is_ok()
            && PostMessageW(Some(edit), WM_KEYUP, WPARAM(13), LPARAM(1)).is_ok()
    }
}
