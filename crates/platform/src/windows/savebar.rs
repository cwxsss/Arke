//! A process-local companion window for standard Windows Save As dialogs.
//! All HWNDs and controls live on this thread. The app publishes paths only.
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

mod navigate;
mod paint;

const BAR_CLASS: PCWSTR = w!("ArkeSaveBar");
const CLICK: u32 = WM_APP + 5;
const CURRENT: usize = 1;
const PATH: usize = 2;
const GO: usize = 3;
const HISTORY: usize = 4;
const COMPUTER: usize = 5;

/// Paths offered by the last active Arke window. No filenames or dialog data are stored.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Locations {
    /// The active local folder.
    pub current: Option<PathBuf>,
    /// Other open folders, followed by recent folders.
    pub history: Vec<PathBuf>,
    /// Known folders and drives with localized labels.
    pub computer: Vec<(String, PathBuf)>,
    /// Localized history button label.
    pub history_label: String,
    /// Localized computer button label.
    pub computer_label: String,
}

#[derive(Default)]
struct Shared {
    locations: Mutex<Option<Locations>>,
    stopped: AtomicBool,
}

/// Owner of the companion thread. Dropping this handle stops the message pump.
pub struct SaveBar(Arc<Shared>);

impl SaveBar {
    /// Start the companion with no dialog or locations selected.
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let data = Arc::clone(&shared);
        if let Err(e) = std::thread::Builder::new()
            .name("arke-save-bar".into())
            .spawn(move || {
                if let Err(e) = run(&data) {
                    log::warn!("Save As bar unavailable: {e}");
                }
            })
        {
            log::warn!("Cannot start Save As bar: {e}");
        }
        Self(shared)
    }

    /// Publish a snapshot, or disable the companion with None.
    pub fn update(&self, locations: Option<Locations>) {
        *self.0.locations.lock() = locations;
    }
}

impl Drop for SaveBar {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

// Let the message pump own all mutable state, including during nested native menu loops.
unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if wp.0 >> 16 == 0 && wp.0 != PATH => {
            let _ = unsafe { PostMessageW(Some(hwnd), CLICK, wp, LPARAM(0)) };
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint::background(hwnd);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => paint::edit(wp),
        WM_DRAWITEM => {
            let draw = unsafe { &*(lp.0 as *const DRAWITEMSTRUCT) };
            paint::button(draw);
            LRESULT(1)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

fn run(shared: &Shared) -> windows::core::Result<()> {
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,

        hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
        lpszClassName: BAR_CLASS,
        ..Default::default()
    };
    unsafe { RegisterClassW(&raw const class) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            BAR_CLASS,
            w!("Arke"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?
    };
    let child = |id: usize, title: PCWSTR| -> windows::core::Result<HWND> {
        let (class, style) = if id == PATH {
            (
                w!("EDIT"),
                WINDOW_STYLE(ES_AUTOHSCROLL as u32) | WINDOW_STYLE(ES_LEFT as u32),
            )
        } else {
            (w!("BUTTON"), WINDOW_STYLE(BS_OWNERDRAW as u32))
        };
        let control = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                title,
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                Some(hwnd),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )?
        };
        Ok(control)
    };
    let mut bar = Bar {
        hwnd,
        dialog: HWND::default(),
        hidden_for: HWND::default(),
        controls: [
            child(CURRENT, w!(""))?,
            child(PATH, w!(""))?,
            child(GO, w!("➜"))?,
            child(HISTORY, w!("↶"))?,
            child(COMPUTER, w!("▣"))?,
        ],
        style: paint::Style::default(),
        bounds: RECT::default(),
        data: Locations::default(),
    };
    unsafe { SetTimer(Some(hwnd), 1, 180, None) };
    let mut msg = MSG::default();
    while !shared.stopped.load(Ordering::Acquire)
        && unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 > 0
    {
        match msg.message {
            WM_TIMER if msg.hwnd == hwnd => bar.refresh(shared),
            CLICK if msg.hwnd == hwnd => bar.click(msg.wParam.0),
            WM_KEYDOWN if msg.wParam.0 == 13 && msg.hwnd == bar.controls[1] => bar.click(GO),
            WM_KEYDOWN if msg.wParam.0 == 27 => bar.dismiss(),
            _ => unsafe {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            },
        }
    }
    let _ = unsafe { DestroyWindow(hwnd) };
    Ok(())
}

fn text(hwnd: HWND) -> String {
    let n = unsafe { GetWindowTextLengthW(hwnd) }.clamp(0, 32767) as usize;
    let mut buf = vec![0u16; n + 1];
    let count = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..count])
}

fn set_text(hwnd: HWND, value: &str) {
    let mut wide = super::os_str_to_wide(value.as_ref());
    wide.push(0);
    let _ = unsafe { SetWindowTextW(hwnd, PCWSTR(wide.as_ptr())) };
}

fn is_save_dialog(hwnd: HWND) -> bool {
    if hwnd.0.is_null()
        || !unsafe { IsWindowVisible(hwnd).as_bool() }
        || unsafe { IsIconic(hwnd).as_bool() }
    {
        return false;
    }
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    if String::from_utf16_lossy(&class[..n]) != "#32770" {
        return false;
    }
    // Require shell file-dialog controls, excluding confirmation and overwrite prompts.
    let shell = [
        w!("DUIViewWndClassName"),
        w!("SHELLDLL_DefView"),
        w!("DirectUIHWND"),
    ]
    .into_iter()
    .any(|class| unsafe { FindWindowExW(Some(hwnd), None, class, None).is_ok() });
    if !shell {
        return false;
    }
    // Programs often customize the title. Match the actual Save button in the OS language.
    let Ok(button) = (unsafe { GetDlgItem(Some(hwnd), 1) }) else {
        return false;
    };
    let mut buffer = [0u16; 128];
    let mut n = 0;
    unsafe {
        SendMessageTimeoutW(
            button,
            WM_GETTEXT,
            WPARAM(buffer.len()),
            LPARAM(buffer.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            100,
            Some(&raw mut n),
        )
    };
    let label = String::from_utf16_lossy(&buffer[..n.min(buffer.len())])
        .to_lowercase()
        .replace('&', "");
    include_str!("savebar/save_verbs.txt")
        .lines()
        .any(|verb| !verb.is_empty() && label.starts_with(verb))
}

struct Bar {
    hwnd: HWND,
    dialog: HWND,
    hidden_for: HWND,
    controls: [HWND; 5],
    style: paint::Style,
    bounds: RECT,
    data: Locations,
}

impl Bar {
    fn dismiss(&mut self) {
        self.hidden_for = self.dialog;
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        let _ = unsafe { SetForegroundWindow(self.dialog) };
    }

    fn refresh(&mut self, shared: &Shared) {
        let foreground = unsafe { GetForegroundWindow() };
        let dialog = if foreground == self.hwnd {
            self.dialog
        } else {
            foreground
        };
        if !is_save_dialog(dialog) || shared.locations.lock().is_none() {
            if !self.dialog.0.is_null() {
                let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.dialog = HWND::default();
                self.hidden_for = HWND::default();
            }
            return;
        }
        if dialog == self.hidden_for {
            return;
        }
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(dialog, &raw mut rect) }.is_err() {
            return;
        }
        let same = self.dialog == dialog;
        let data = shared.locations.lock();
        let Some(locations) = data.as_ref() else {
            return;
        };
        if same
            && rect == self.bounds
            && *locations == self.data
            && unsafe { IsWindowVisible(self.hwnd).as_bool() }
        {
            return;
        }
        self.data.clone_from(locations);
        drop(data);
        self.dialog = dialog;
        self.bounds = rect;
        if !same {
            set_text(self.controls[1], "");
        }
        let current = self.data.current.as_deref();
        let name = current.map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy());
        set_text(self.controls[0], name.as_deref().unwrap_or("Arke"));
        set_text(self.controls[3], &self.data.history_label);
        set_text(self.controls[4], &self.data.computer_label);
        self.style.position(
            self.hwnd,
            self.dialog,
            &self.controls,
            rect,
            current.is_some(),
        );
    }

    fn menu(&self, computer: bool) -> Option<PathBuf> {
        let menu = unsafe { CreatePopupMenu() }.ok()?;
        let entries: Vec<_> = if computer {
            self.data.computer.clone()
        } else {
            self.data
                .history
                .iter()
                .map(|p| (p.display().to_string(), p.clone()))
                .collect()
        };
        for (i, (label, _)) in entries.iter().enumerate() {
            let mut wide = super::os_str_to_wide(label.replace('&', "&&").as_ref());
            wide.push(0);
            let _ = unsafe { AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(wide.as_ptr())) };
        }
        let mut rect = RECT::default();
        let chosen = unsafe {
            let _ = GetWindowRect(self.controls[if computer { 4 } else { 3 }], &raw mut rect);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_NONOTIFY,
                rect.right,
                rect.bottom,
                None,
                self.hwnd,
                None,
            )
            .0;
            let _ = DestroyMenu(menu);
            chosen
        };
        entries
            .into_iter()
            .nth(usize::try_from(chosen - 1).ok()?)
            .map(|(_, path)| path)
    }

    fn click(&mut self, id: usize) {
        let path = match id {
            CURRENT => self.data.current.clone(),
            GO => Some(PathBuf::from(
                text(self.controls[1]).trim().trim_matches('"'),
            )),
            HISTORY | COMPUTER => self.menu(id == COMPUTER),
            _ => None,
        };
        let Some(path) = path else { return };
        if !is_save_dialog(self.dialog) || !path.is_absolute() {
            return;
        }
        let _ = unsafe { SetForegroundWindow(self.dialog) };
        if navigate::navigate(self.dialog, &path) {
            set_text(self.controls[1], "");
        } else {
            set_text(self.controls[1], &path.display().to_string());
        }
    }
}
