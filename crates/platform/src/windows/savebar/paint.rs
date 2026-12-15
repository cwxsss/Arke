//! Painting for the Save As companion. Keep native buttons and an EDIT for IME,
//! accessibility and keyboard handling. All measurements below are at 96 DPI.
use super::{COMPUTER, CURRENT, GO, HISTORY};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const WHITE: COLORREF = rgb(255, 255, 255);
const INK: COLORREF = rgb(36, 43, 52);
const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    COLORREF(r | (g << 8) | (b << 16))
}

fn scale(hwnd: HWND) -> impl Fn(i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    move |n| (n * dpi + 48) / 96
}

#[derive(Default)]
pub(super) struct Style {
    font: HFONT,
    font_height: i32,
}

impl Drop for Style {
    fn drop(&mut self) {
        if !self.font.0.is_null() {
            let _ = unsafe { DeleteObject(self.font.into()) };
        }
    }
}

impl Style {
    fn font(&mut self, height: i32, controls: &[HWND; 5]) {
        if height == self.font_height {
            return;
        }
        unsafe {
            let font = CreateFontW(
                -height,
                0,
                0,
                0,
                FW_NORMAL.0.cast_signed(),
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Microsoft YaHei UI"),
            );
            if font.0.is_null() {
                return;
            }
            for control in controls {
                SendMessageW(
                    *control,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            *self = Self {
                font,
                font_height: height,
            };
        }
    }

    pub(super) fn position(
        &mut self,
        bar: HWND,
        dialog: HWND,
        controls: &[HWND; 5],
        rect: RECT,
        has_current: bool,
    ) {
        let mut mon = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = unsafe { MonitorFromWindow(dialog, MONITOR_DEFAULTTONEAREST) };
        if !unsafe { GetMonitorInfoW(monitor, &raw mut mon) }.as_bool() {
            return;
        }
        let p = scale(dialog);
        let work = mon.rcWork;
        let width = (rect.right - rect.left - p(16)).min(work.right - work.left);
        let height = p(46);
        if width < p(216) {
            let _ = unsafe { ShowWindow(bar, SW_HIDE) };
            return;
        }
        let x = (rect.left + p(8)).clamp(work.left, work.right - width);
        let y = if rect.bottom + p(8) + height <= work.bottom {
            rect.bottom + p(8)
        } else if rect.top - p(8) - height >= work.top {
            rect.top - height - p(8)
        } else {
            (rect.bottom.min(work.bottom) - p(168)).max(work.top)
        };
        self.font(p(14), controls);
        let mut extent = SIZE::default();
        if has_current {
            let label = super::text(controls[0]).encode_utf16().collect::<Vec<_>>();
            unsafe {
                let dc = GetDC(Some(bar));
                let old = SelectObject(dc, self.font.into());
                let _ = GetTextExtentPoint32W(dc, &label, &raw mut extent);
                SelectObject(dc, old);
                ReleaseDC(Some(bar), dc);
            }
        }
        let lead = if has_current {
            (extent.cx + p(43)).min(width / 3).min(p(264))
        } else {
            0
        };
        let start = p(9) + lead;
        let end = width - p(85);
        let parts = [
            (p(8), lead, p(30)),
            (start + p(30), end - start - p(41), p(20)),
            (start + p(5), p(23), p(22)),
            (width - p(78), p(32), p(30)),
            (width - p(43), p(32), p(30)),
        ];
        unsafe {
            let _ = SetWindowPos(bar, Some(HWND_TOPMOST), x, y, width, height, SWP_NOACTIVATE);
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, p(14), p(14));
            if SetWindowRgn(bar, Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
            }
            for (control, (left, w, h)) in controls.iter().zip(parts) {
                let _ = SetWindowPos(
                    *control,
                    None,
                    left,
                    (height - h) / 2,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            let _ = InvalidateRect(Some(bar), None, false);
            let _ = ShowWindow(bar, SW_SHOWNOACTIVATE);
        }
    }
}

pub(super) fn edit(wp: WPARAM) -> LRESULT {
    unsafe {
        let dc = HDC(wp.0 as *mut _);
        SetBkColor(dc, WHITE);
        SetTextColor(dc, INK);
        LRESULT(GetStockObject(WHITE_BRUSH).0 as isize)
    }
}

fn rounded(dc: HDC, bounds: RECT, diameter: i32, border: COLORREF, fill: COLORREF) {
    unsafe {
        SelectObject(dc, GetStockObject(DC_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCPenColor(dc, border);
        SetDCBrushColor(dc, fill);
        let _ = RoundRect(
            dc,
            bounds.left,
            bounds.top,
            bounds.right,
            bounds.bottom,
            diameter,
            diameter,
        );
    }
}

pub(super) fn background(hwnd: HWND) {
    let p = scale(hwnd);
    let mut ps = PAINTSTRUCT::default();
    let mut rect = RECT::default();
    let mut edit = RECT::default();
    unsafe {
        let dc = BeginPaint(hwnd, &raw mut ps);
        let _ = GetClientRect(hwnd, &raw mut rect);
        rounded(dc, rect, p(14), rgb(181, 188, 198), WHITE);
        if let Ok(control) = GetDlgItem(Some(hwnd), super::PATH as i32)
            && GetWindowRect(control, &raw mut edit).is_ok()
        {
            let mut origin = windows::Win32::Foundation::POINT::default();
            let _ = ClientToScreen(hwnd, &raw mut origin);
            let top = (rect.bottom - p(28)) / 2;
            let field = RECT {
                left: edit.left - origin.x - p(30),
                right: edit.right - origin.x + p(11),
                top,
                bottom: top + p(28),
            };
            rounded(dc, field, p(28), rgb(200, 208, 218), WHITE);
        }
        let _ = EndPaint(hwnd, &raw const ps);
    }
}

pub(super) fn button(draw: &DRAWITEMSTRUCT) {
    let dc = draw.hDC;
    let id = draw.CtlID as usize;
    let p = scale(draw.hwndItem);
    let r = draw.rcItem;
    let x = if id == CURRENT { p(17) } else { r.right / 2 };
    let y = r.bottom / 2;
    let area = |w: i32, h: i32| RECT {
        left: x - p(w),
        top: y - p(h),
        right: x + p(w),
        bottom: y + p(h),
    };
    let pressed = draw.itemState.0 & ODS_SELECTED.0 != 0;
    let bg = if pressed { rgb(225, 239, 253) } else { WHITE };
    unsafe {
        let saved = SaveDC(dc);
        let _ = FillRect(dc, &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
        if pressed {
            rounded(dc, r, p(10), bg, bg);
        }
        match id {
            CURRENT => {
                let gold = rgb(239, 171, 45);
                let tab = RECT {
                    right: x,
                    bottom: y,
                    ..area(9, 8)
                };
                rounded(dc, tab, p(3), gold, gold);
                rounded(dc, area(9, 6), p(3), gold, rgb(255, 208, 82));
                let mut label = super::text(draw.hwndItem)
                    .encode_utf16()
                    .collect::<Vec<_>>();
                let mut bounds = RECT {
                    left: p(32),
                    right: r.right - p(6),
                    ..r
                };
                let font = SendMessageW(draw.hwndItem, WM_GETFONT, None, None);
                SelectObject(dc, HGDIOBJ(font.0 as *mut _));
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, INK);
                DrawTextW(
                    dc,
                    &mut label,
                    &raw mut bounds,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
            }
            COMPUTER => {
                let metal = rgb(85, 104, 121);
                rounded(
                    dc,
                    RECT {
                        top: y,
                        bottom: y + p(8),
                        ..area(2, 0)
                    },
                    1,
                    metal,
                    metal,
                );
                rounded(
                    dc,
                    RECT {
                        top: y + p(7),
                        bottom: y + p(9),
                        ..area(6, 0)
                    },
                    2,
                    metal,
                    metal,
                );
                let screen = RECT {
                    top: y - p(8),
                    bottom: y + p(5),
                    ..area(9, 0)
                };
                rounded(dc, screen, p(2), rgb(34, 120, 174), rgb(52, 166, 227));
                rounded(
                    dc,
                    RECT {
                        top: y + p(2),
                        ..screen
                    },
                    1,
                    rgb(65, 199, 216),
                    rgb(65, 199, 216),
                );
            }
            HISTORY | GO => {
                let history = id == HISTORY;
                let color = if history {
                    rgb(22, 148, 90)
                } else {
                    rgb(93, 103, 116)
                };
                let pen = CreatePen(PS_SOLID, p(1) + 1, color);
                let old = SelectObject(dc, pen.into());
                SelectObject(dc, GetStockObject(NULL_BRUSH));
                if history {
                    let _ = Ellipse(dc, x - p(8), y - p(8), x + p(8), y + p(8));
                    let _ = MoveToEx(dc, x - p(9), y - p(8), None);
                    let _ = LineTo(dc, x - p(9), y - p(3));
                    let _ = LineTo(dc, x - p(4), y - p(3));
                    let _ = MoveToEx(dc, x, y - p(5), None);
                    let _ = LineTo(dc, x, y);
                    let _ = LineTo(dc, x + p(4), y + p(3));
                } else {
                    let _ = Ellipse(dc, x - p(8), y - p(8), x + p(5), y + p(5));
                    let _ = MoveToEx(dc, x + p(3), y + p(3), None);
                    let _ = LineTo(dc, x + p(8), y + p(8));
                }
                SelectObject(dc, old);
                let _ = DeleteObject(pen.into());
            }
            _ => {}
        }
        let _ = RestoreDC(dc, saved);
    }
}
