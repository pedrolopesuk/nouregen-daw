use eframe::{CreationContext, egui::Context};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, ptr};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::{
        Dwm::{DWMWA_CAPTION_COLOR, DwmSetWindowAttribute},
        Gdi::{
            ClientToScreen, CreateFontIndirectW, CreateSolidBrush, DT_CENTER, DT_HIDEPREFIX,
            DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, FillRect, GetDC,
            GetTextExtentPoint32W, GetWindowDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
            TRANSPARENT,
        },
    },
    UI::{
        Controls::{
            DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_HOTLIGHT, ODS_NOACCEL, ODS_SELECTED, ODT_MENU,
        },
        HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            AppendMenuW, CheckMenuItem, CreateMenu, CreatePopupMenu, DestroyMenu, DrawMenuBar,
            GetClientRect, GetMenu, GetWindowRect, HMENU, IsWindow, MENUINFO, MENUITEMINFOW,
            MF_BYCOMMAND, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
            MFT_OWNERDRAW, MIIM_DATA, MIIM_FTYPE, MIM_BACKGROUND, MNC_EXECUTE, NONCLIENTMETRICSW,
            SPI_GETNONCLIENTMETRICS, SetMenu, SetMenuInfo, SetMenuItemInfoW, WM_COMMAND,
            WM_DRAWITEM, WM_MEASUREITEM, WM_MENUCHAR, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT,
        },
    },
};

pub const NEW: u16 = 1000;
pub const OPEN: u16 = 1001;
pub const SAVE: u16 = 1002;
pub const SAVE_AS: u16 = 1003;
pub const IMPORT: u16 = 1004;
pub const EXPORT: u16 = 1005;
pub const DEMO: u16 = 1006;
pub const EXPORT_MIDI: u16 = 1007;
pub const PREFERENCES: u16 = 1008;
pub const UNDO: u16 = 1010;
pub const REDO: u16 = 1011;
pub const CUT: u16 = 1012;
pub const COPY: u16 = 1013;
pub const PASTE: u16 = 1014;
pub const DUPLICATE: u16 = 1015;
pub const DELETE: u16 = 1016;
pub const LOOP_SELECTION: u16 = 1017;
pub const CONSOLIDATE: u16 = 1018;
pub const INSERT_SILENCE: u16 = 1019;
pub const DUPLICATE_TIME: u16 = 1020;
pub const DELETE_TIME: u16 = 1021;
pub const BOUNCE: u16 = 1022;
pub const QUICK_BOUNCE: u16 = 1023;
pub const BOUNCE_NEW_TRACK: u16 = 1024;
pub const RESTORE_BOUNCE: u16 = 1025;
pub const SELECT_LOOP: u16 = 1026;
pub const LIBRARY: u16 = 1030;
pub const FULL_HEIGHT_LIBRARY: u16 = 1031;
pub const FULLSCREEN: u16 = 1032;
pub const DETAIL_WORKSPACE: u16 = 1033;
pub const CONTROL_SET: u16 = 1040;
pub const EDIT_CUSTOM_A: u16 = 1050;
pub const EDIT_CUSTOM_B: u16 = 1051;
pub const SHORTCUTS: u16 = 1060;
pub const UI_SCALE: u16 = 1064;

const SUBCLASS_ID: usize = 0x5441;
const CHROME: u32 = 0x242322;
const MENU_LABELS: [&str; 4] = ["&File", "&Edit", "&View", "&Help"];

struct State {
    ctx: Context,
    commands: RefCell<Vec<u16>>,
}

pub struct NativeMenu {
    hwnd: HWND,
    menu: HMENU,
    state: Box<State>,
    checks: Option<(bool, bool, usize, u16)>,
    background: windows_sys::Win32::Graphics::Gdi::HBRUSH,
}

impl NativeMenu {
    pub fn attach(context: &CreationContext<'_>) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = context.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = handle.hwnd.get() as HWND;
        let menu = unsafe { CreateMenu() };
        if menu.is_null() {
            return None;
        }
        let state = Box::new(State {
            ctx: context.egui_ctx.clone(),
            commands: RefCell::new(Vec::new()),
        });
        if !populate(menu)
            || unsafe {
                SetWindowSubclass(
                    hwnd,
                    Some(dispatch),
                    SUBCLASS_ID,
                    (&*state as *const State) as usize,
                )
            } == 0
        {
            unsafe { DestroyMenu(menu) };
            return None;
        }
        let background = unsafe { CreateSolidBrush(CHROME) };
        if !background.is_null() {
            let chrome = MENUINFO {
                cbSize: std::mem::size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND,
                hbrBack: background,
                ..Default::default()
            };
            unsafe {
                SetMenuInfo(menu, &chrome);
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_COLOR as u32,
                    (&CHROME as *const u32).cast(),
                    4,
                );
            }
            for index in 0..MENU_LABELS.len() {
                let style = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_DATA,
                    fType: MFT_OWNERDRAW,
                    dwItemData: SUBCLASS_ID + index,
                    ..Default::default()
                };
                unsafe { SetMenuItemInfoW(menu, index as u32, 1, &style) };
            }
        }
        if unsafe { SetMenu(hwnd, menu) } == 0 {
            unsafe {
                RemoveWindowSubclass(hwnd, Some(dispatch), SUBCLASS_ID);
                DestroyMenu(menu);
                DeleteObject(background);
            }
            return None;
        }
        unsafe { DrawMenuBar(hwnd) };
        Some(Self {
            hwnd,
            menu,
            state,
            checks: None,
            background,
        })
    }

    pub fn take(&self) -> Vec<u16> {
        self.state.commands.take()
    }

    pub fn update_checks(&mut self, library: bool, full_height: bool, skin: usize, scale: u16) {
        let checks = (library, full_height, skin, scale);
        if self.checks == Some(checks) {
            return;
        }
        self.checks = Some(checks);
        let mut entries = vec![(LIBRARY, library), (FULL_HEIGHT_LIBRARY, full_height)];
        entries.extend(
            crate::view::ControlSet::ALL
                .into_iter()
                .enumerate()
                .map(|(i, _)| (CONTROL_SET + i as u16, skin == i)),
        );
        entries.extend(
            crate::app::UI_SCALES
                .into_iter()
                .enumerate()
                .map(|(i, entry)| (UI_SCALE + i as u16, scale == entry)),
        );
        for (id, checked) in entries {
            unsafe {
                CheckMenuItem(
                    self.menu,
                    u32::from(id),
                    MF_BYCOMMAND | if checked { MF_CHECKED } else { MF_UNCHECKED },
                );
            }
        }
    }
}

impl Drop for NativeMenu {
    fn drop(&mut self) {
        unsafe {
            // DestroyWindow releases its assigned menu. Detach and release it here if the window survives.
            if IsWindow(self.hwnd) != 0 {
                RemoveWindowSubclass(self.hwnd, Some(dispatch), SUBCLASS_ID);
                if GetMenu(self.hwnd) == self.menu {
                    SetMenu(self.hwnd, ptr::null_mut());
                }
                DestroyMenu(self.menu);
            }
            DeleteObject(self.background);
        }
    }
}

enum Entry<'a> {
    Item(u16, &'a str),
    Sub(&'a str, &'a [Entry<'a>]),
    Separator,
}

fn append(menu: HMENU, entries: &[Entry<'_>]) -> bool {
    for entry in entries {
        let ok = match entry {
            Entry::Separator => unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) != 0 },
            Entry::Item(id, label) => {
                let wide = label.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
                unsafe { AppendMenuW(menu, MF_STRING, usize::from(*id), wide.as_ptr()) != 0 }
            }
            Entry::Sub(label, children) => {
                let child = unsafe { CreatePopupMenu() };
                if child.is_null() {
                    return false;
                }
                let wide = label.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
                let added = append(child, children)
                    && unsafe { AppendMenuW(menu, MF_POPUP, child as usize, wide.as_ptr()) != 0 };
                if !added {
                    unsafe { DestroyMenu(child) };
                }
                added
            }
        };
        if !ok {
            return false;
        }
    }
    true
}

fn populate(menu: HMENU) -> bool {
    use Entry::{Item, Separator, Sub};
    let sets: Vec<_> = crate::view::ControlSet::ALL
        .iter()
        .enumerate()
        .map(|(i, set)| Item(CONTROL_SET + i as u16, set.label()))
        .collect();
    append(
        menu,
        &[
            Sub(
                MENU_LABELS[0],
                &[
                    Item(NEW, "&New Project\tCtrl+N"),
                    Item(OPEN, "&Open…\tCtrl+O"),
                    Item(SAVE, "&Save\tCtrl+S"),
                    Item(SAVE_AS, "Save &As…\tCtrl+Shift+S"),
                    Separator,
                    Item(IMPORT, "&Import Audio or MIDI…"),
                    Item(EXPORT, "&Export Audio…\tCtrl+Shift+R"),
                    Item(EXPORT_MIDI, "Export Selected MIDI Clip…\tCtrl+Shift+E"),
                    Separator,
                    Item(PREFERENCES, "&Preferences…\tCtrl+,"),
                    Separator,
                    Item(DEMO, "Open Pasaj &Demo"),
                ],
            ),
            Sub(
                MENU_LABELS[1],
                &[
                    Item(UNDO, "&Undo\tCtrl+Z"),
                    Item(REDO, "&Redo\tCtrl+Y"),
                    Separator,
                    Item(CUT, "Cu&t\tCtrl+X"),
                    Item(COPY, "&Copy\tCtrl+C"),
                    Item(PASTE, "&Paste\tCtrl+V"),
                    Item(DUPLICATE, "&Duplicate\tCtrl+D"),
                    Item(DELETE, "De&lete\tDel"),
                    Separator,
                    Item(LOOP_SELECTION, "Loop Selection\tCtrl+L"),
                    Item(SELECT_LOOP, "Select Loop Material\tCtrl+Shift+L"),
                    Item(CONSOLIDATE, "Consolidate\tCtrl+J"),
                    Item(BOUNCE, "Bounce in Place…\tCtrl+Shift+J"),
                    Item(QUICK_BOUNCE, "Quick Bounce in Place\tCtrl+Alt+J"),
                    Item(BOUNCE_NEW_TRACK, "Bounce to New Track"),
                    Item(RESTORE_BOUNCE, "Restore Bounce Source"),
                    Sub(
                        "Time edits",
                        &[
                            Item(INSERT_SILENCE, "Insert Silence\tCtrl+I"),
                            Item(DUPLICATE_TIME, "Duplicate Time\tCtrl+Shift+D"),
                            Item(DELETE_TIME, "Delete Time\tCtrl+Shift+Del"),
                        ],
                    ),
                ],
            ),
            Sub(
                MENU_LABELS[2],
                &[
                    Item(LIBRARY, "&Library"),
                    Item(FULL_HEIGHT_LIBRARY, "Full-height Library"),
                    Item(DETAIL_WORKSPACE, "Show/Hide &Bottom Panel\tCtrl+Alt+L"),
                    Item(FULLSCREEN, "Full Screen\tF11"),
                    Separator,
                    Sub("Control set", &sets),
                    Sub(
                        "Interface scale",
                        &[
                            Item(UI_SCALE, "100%"),
                            Item(UI_SCALE + 1, "110%"),
                            Item(UI_SCALE + 2, "125%"),
                            Item(UI_SCALE + 3, "140%"),
                        ],
                    ),
                    Item(EDIT_CUSTOM_A, "Edit Custom A…"),
                    Item(EDIT_CUSTOM_B, "Edit Custom B…"),
                ],
            ),
            Sub(MENU_LABELS[3], &[Item(SHORTCUTS, "&Keyboard shortcuts")]),
        ],
    )
}

unsafe fn draw_menu_label(hwnd: HWND, message: u32, param: LPARAM) -> bool {
    let (kind, data) = if message == WM_MEASUREITEM {
        let item = unsafe { &*(param as *const MEASUREITEMSTRUCT) };
        (item.CtlType, item.itemData)
    } else {
        let item = unsafe { &*(param as *const DRAWITEMSTRUCT) };
        (item.CtlType, item.itemData)
    };
    let Some(label) = data
        .checked_sub(SUBCLASS_ID)
        .and_then(|index| MENU_LABELS.get(index))
    else {
        return false;
    };
    if kind != ODT_MENU {
        return false;
    }
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let font = if SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
            0,
            dpi,
        ) != 0
        {
            CreateFontIndirectW(&metrics.lfMenuFont)
        } else {
            ptr::null_mut()
        };
        let wide: Vec<u16> = label.encode_utf16().collect();
        let dc = if message == WM_MEASUREITEM {
            GetDC(hwnd)
        } else {
            (*(param as *const DRAWITEMSTRUCT)).hDC
        };
        let old = if font.is_null() {
            ptr::null_mut()
        } else {
            SelectObject(dc, font)
        };
        if message == WM_MEASUREITEM {
            let item = &mut *(param as *mut MEASUREITEMSTRUCT);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, wide.as_ptr().add(1), (wide.len() - 1) as i32, &mut size);
            item.itemWidth = size.cx as u32 + 12 * dpi / 96;
            item.itemHeight = size.cy as u32 + 3 * dpi / 96;
        } else {
            let item = &*(param as *const DRAWITEMSTRUCT);
            let highlighted = item.itemState & (ODS_SELECTED | ODS_HOTLIGHT) != 0;
            let fill = CreateSolidBrush(if highlighted { 0x51463b } else { CHROME });
            FillRect(dc, &item.rcItem, fill);
            DeleteObject(fill);
            let old_color = SetTextColor(dc, 0xf1eeeb);
            let old_mode = SetBkMode(dc, TRANSPARENT as i32);
            let flags = DT_CENTER
                | DT_VCENTER
                | DT_SINGLELINE
                | if item.itemState & ODS_NOACCEL != 0 {
                    DT_HIDEPREFIX
                } else {
                    0
                };
            let mut bounds = item.rcItem;
            DrawTextW(dc, wide.as_ptr(), wide.len() as i32, &mut bounds, flags);
            SetBkMode(dc, old_mode);
            SetTextColor(dc, old_color);
        }
        if !old.is_null() {
            SelectObject(dc, old);
        }
        if !font.is_null() {
            DeleteObject(font);
        }
        if message == WM_MEASUREITEM {
            ReleaseDC(hwnd, dc);
        }
    }
    true
}

fn tint_menu_separator(hwnd: HWND) {
    let mut client = RECT::default();
    let mut window = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        if GetMenu(hwnd).is_null()
            || GetClientRect(hwnd, &mut client) == 0
            || GetWindowRect(hwnd, &mut window) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
            || origin.y <= window.top
        {
            return;
        }
        let dc = GetWindowDC(hwnd);
        if !dc.is_null() {
            let left = origin.x - window.left;
            let bottom = origin.y - window.top;
            let rule = RECT {
                left,
                top: bottom - 1,
                right: left + client.right,
                bottom,
            };
            let brush = CreateSolidBrush(CHROME);
            if !brush.is_null() {
                FillRect(dc, &rule, brush);
                DeleteObject(brush);
            }
            ReleaseDC(hwnd, dc);
        }
    }
}

unsafe extern "system" fn dispatch(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if matches!(message, WM_MEASUREITEM | WM_DRAWITEM)
        && lparam != 0
        && unsafe { draw_menu_label(hwnd, message, lparam) }
    {
        return 1;
    }
    if message == WM_MENUCHAR && lparam == unsafe { GetMenu(hwnd) } as LPARAM {
        let mnemonic = (wparam as u8).to_ascii_lowercase();
        if let Some(index) = MENU_LABELS
            .iter()
            .position(|label| label.as_bytes()[1].to_ascii_lowercase() == mnemonic)
        {
            return ((MNC_EXECUTE as usize) << 16 | index) as LRESULT;
        }
    }
    let command = (wparam & 0xFFFF) as u16;
    if message == WM_COMMAND && lparam == 0 && (NEW..=UI_SCALE + 3).contains(&command) {
        // The boxed state stays alive until the subclass is removed on this UI thread.
        let state = unsafe { &*(data as *const State) };
        if let Ok(mut queue) = state.commands.try_borrow_mut()
            && queue.len() < 32
        {
            queue.push(command);
        }
        state.ctx.request_repaint();
        return 0;
    }
    if message == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(dispatch), id) };
    }
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    if matches!(message, WM_NCPAINT | WM_NCACTIVATE) {
        tint_menu_separator(hwnd);
    }
    result
}
