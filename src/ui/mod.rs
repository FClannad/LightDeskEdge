use crate::model::{List, Task};
use std::{
    cell::RefCell,
    mem::size_of,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Controls::{EM_SETLIMITTEXT, EM_SETSEL, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
};
mod actions;
mod menu;
mod paint;
use paint::Art;

const CLASS: *const u16 = w!("DeskEdge.List.1");
const TITLE: *const u16 = w!("桌边清单");
const TRAY: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const CHECK_LEAVE: u32 = WM_APP + 3;
const HOVER: usize = 1;
const LEAVE: usize = 2;
const SLIDE: usize = 3;
const WIDTH: i32 = 364;
const TOP: i32 = 58;
const ROW: i32 = 42;
const LIMIT: usize = 7;
const PLAY_X: i32 = 276;
const MOVE_X: i32 = 308;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn alert(s: &str) {
    MessageBoxW(
        null_mut(),
        wide(s).as_ptr(),
        TITLE,
        MB_OK | MB_ICONWARNING | MB_TOPMOST,
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Add,
    Edit(usize),
    Link(usize),
    Group(bool),
}
#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    to: usize,
}
struct App {
    hwnd: HWND,
    edit: HWND,
    art: Art,
    list: List,
    path: PathBuf,
    mode: Mode,
    opened: bool,
    pinned: bool,
    offset: usize,
    drag: Option<Drag>,
    hot: (i32, i32),
    slide: i32,
    waiting: bool,
    hotkey: bool,
    taskbar: u32,
    undo: Option<List>,
    tip_text: Vec<u16>,
}
// Native controls can synchronously call back into the parent during a resize or a menu.
thread_local! {
    static APP:RefCell<Option<App>>=const{RefCell::new(None)};
    static COMPOSING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
    static PREVIOUS:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};
}

impl App {
    fn px(&self, n: i32) -> i32 {
        self.art.px(n)
    }
    fn height(&self) -> i32 {
        TOP + ROW * (self.list.tasks().len().clamp(2, LIMIT) as i32) + 68
    }
    fn row(&self, y: i32) -> Option<usize> {
        if y < TOP {
            return None;
        }
        let i = ((y - TOP) / ROW) as usize;
        (i < LIMIT && i + self.offset < self.list.tasks().len()).then_some(i + self.offset)
    }
    unsafe fn refresh(&self) {
        InvalidateRect(self.hwnd, null(), 0);
    }
    unsafe fn layout(&mut self) {
        let mut work = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let full = self.px(WIDTH);
        let x =
            work.left + (work.right - work.left - full).max(0) * self.list.position as i32 / 100;
        let (handle, bar) = if self.list.compact {
            (104, 4)
        } else {
            (134, 27)
        };
        let (width, height) = if self.opened {
            (full, self.px(self.height() - self.slide))
        } else {
            (self.px(handle), self.px(bar))
        };
        SetWindowPos(
            self.hwnd,
            HWND_TOPMOST,
            x + (full - width) / 2,
            work.top,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let r = self.px(14);
        let region = CreateRoundRectRgn(0, -r, width + 1, height + 1, r, r);
        if SetWindowRgn(self.hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
        if self.opened && self.slide == 0 {
            MoveWindow(
                self.edit,
                self.px(28),
                self.px(self.height() - 47),
                self.px(270),
                self.px(23),
                1,
            );
            ShowWindow(self.edit, SW_SHOWNA);
        } else {
            ShowWindow(self.edit, SW_HIDE);
        }
        self.refresh();
    }
    unsafe fn open(&mut self, focus: bool) {
        self.cancel_hover();
        KillTimer(self.hwnd, LEAVE);
        if !self.opened {
            self.opened = true;
            let mut animate = 0i32;
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animate as *mut i32).cast(),
                0,
            );
            if !focus && animate != 0 {
                self.slide = self.height() - 35;
                SetTimer(self.hwnd, SLIDE, 15, None);
            }
        }
        if focus {
            self.slide = 0;
            KillTimer(self.hwnd, SLIDE);
        }
        self.layout();
        if focus {
            SetForegroundWindow(self.hwnd);
            SetFocus(self.edit);
        }
    }
    unsafe fn fold(&mut self) {
        self.pinned = false;
        self.opened = false;
        self.slide = 0;
        self.hot = (-1, -1);
        self.drag = None;
        self.cancel_hover();
        KillTimer(self.hwnd, SLIDE);
        KillTimer(self.hwnd, LEAVE);
        if GetFocus() == self.edit {
            SetFocus(self.hwnd);
        }
        self.layout();
        let previous = PREVIOUS.get();
        if GetForegroundWindow() == self.hwnd
            && previous != self.hwnd
            && IsWindowVisible(previous) != 0
        {
            SetForegroundWindow(previous);
        }
    }
    unsafe fn cancel_hover(&mut self) {
        self.waiting = false;
        KillTimer(self.hwnd, HOVER);
    }
    unsafe fn inside(&self) -> bool {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let mut r = RECT::default();
        GetWindowRect(self.hwnd, &mut r);
        PtInRect(&r, p) != 0
    }
    unsafe fn check_leave(&mut self) {
        if self.inside() {
            return;
        }
        self.hot = (-1, -1);
        self.cancel_hover();
        self.refresh();
        if self.opened && !self.pinned && self.drag.is_none() && GetFocus() != self.edit {
            SetTimer(self.hwnd, LEAVE, self.list.leave, None);
        }
    }
    unsafe fn timer(&mut self, id: usize) {
        match id {
            SLIDE => {
                self.slide = (self.slide * 2 / 3 - 6).max(0);
                if self.slide == 0 {
                    KillTimer(self.hwnd, SLIDE);
                }
                self.layout();
            }
            HOVER => {
                self.cancel_hover();
                if !self.opened && self.inside() {
                    self.open(false);
                }
            }
            LEAVE => {
                KillTimer(self.hwnd, LEAVE);
                if self.opened
                    && !self.inside()
                    && !self.pinned
                    && GetFocus() != self.edit
                    && self.drag.is_none()
                {
                    self.fold()
                }
            }
            _ => {}
        }
    }
    unsafe fn changed(&mut self, before: List) -> bool {
        if let Err(e) = self.list.save(&self.path) {
            self.list = before;
            alert(&format!("保存失败，本次更改已撤销。\n{e}"));
            self.refresh();
            return false;
        }
        self.undo = Some(before);
        self.offset = self
            .offset
            .min(self.list.tasks().len().saturating_sub(LIMIT));
        self.layout();
        true
    }
    unsafe fn text(&self) -> String {
        let len = GetWindowTextLengthW(self.edit) + 1;
        let mut buf = vec![0; len as usize];
        let n = GetWindowTextW(self.edit, buf.as_mut_ptr(), len);
        String::from_utf16_lossy(&buf[..n as usize])
    }
    unsafe fn start(&mut self, mode: Mode) {
        if mode != Mode::Add
            && !self.text().is_empty()
            && MessageBoxW(
                self.hwnd,
                w!("放弃当前输入的内容？"),
                TITLE,
                MB_YESNO | MB_DEFBUTTON2,
            ) != IDYES
        {
            return;
        }
        self.mode = mode;
        let s = match mode {
            Mode::Edit(i) => &self.list.tasks()[i].title,
            Mode::Link(i) => self.list.tasks()[i].link.as_deref().unwrap_or(""),
            Mode::Group(false) => &self.list.groups[self.list.active].name,
            _ => "",
        };
        SetWindowTextW(self.edit, wide(s).as_ptr());
        if mode != Mode::Add {
            self.open(true);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
        }
        self.refresh();
    }
    unsafe fn submit(&mut self) {
        let input = self.text();
        let s = input.trim();
        if s.is_empty() {
            SetFocus(self.edit);
            return;
        }
        let before = self.list.clone();
        match self.mode {
            Mode::Add => {
                self.list.items().insert(0, Task::from_input(s));
                self.offset = 0;
            }
            Mode::Edit(i) => self.list.items()[i].title = s.into(),
            Mode::Link(i) => {
                if let Err(e) = self.list.items()[i].set_link(s) {
                    alert(e);
                    SetFocus(self.edit);
                    return;
                }
            }
            Mode::Group(new) => {
                if let Err(e) = self.list.rename(new, s) {
                    alert(e);
                    return;
                }
                self.offset = 0;
            }
        }
        if self.changed(before) {
            self.start(Mode::Add);
            SetFocus(self.hwnd);
            self.check_leave();
        }
    }
    unsafe fn key(&mut self, key: u16) {
        if key == VK_RETURN {
            self.submit();
            return;
        }
        if self.mode != Mode::Add || !self.text().is_empty() {
            self.start(Mode::Add);
            SetFocus(self.hwnd);
            self.check_leave();
        } else {
            self.fold();
        }
    }
    unsafe fn mouse(&mut self, x: i32, y: i32) {
        track(self.hwnd);
        KillTimer(self.hwnd, LEAVE);
        if !self.opened {
            if !self.waiting {
                self.waiting = true;
                SetTimer(self.hwnd, HOVER, self.list.delay, None);
            }
            return;
        }
        if self.mode == Mode::Add && self.drag.is_none() && (66..MOVE_X).contains(&x) {
            if let Some(i) = self.row(y) {
                let task = &self.list.tasks()[i];
                if task.link.is_some() || (x >= PLAY_X && task.script.is_some()) {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                }
            }
        }
        if self.hot != (x, y) {
            let old = self.hot;
            self.hot = (x, y);
            if let Some(mut drag) = self.drag {
                if let Some(i) = self.row(y) {
                    drag.to = i;
                    self.drag = Some(drag);
                }
            }
            if self.row(old.1) != self.row(y) || old.1 < 54 || y < 54 {
                self.refresh();
            }
        }
    }
    unsafe fn click(&mut self, x: i32, y: i32) {
        if !self.opened {
            self.open(true);
            return;
        }
        if self.slide > 0 {
            return;
        }
        if y < 54 && x >= 325 {
            self.fold();
            return;
        }
        if y < 54 && x >= 293 {
            self.pinned = !self.pinned;
            self.refresh();
            return;
        }
        if y >= self.height() - 58 && y < self.height() - 10 {
            if x >= 306 {
                self.submit()
            } else {
                SetFocus(self.edit);
            }
            return;
        }
        SetFocus(self.hwnd);
        if y < 54 && x >= 258 {
            self.menu(None, false);
            return;
        }
        if self.mode != Mode::Add {
            SetFocus(self.edit);
            return;
        }
        if y < 54 {
            if x >= 217 {
                self.menu(None, true);
            } else {
                let idx = if x < 115 { 0 } else { self.list.active.max(1) };
                if idx < self.list.groups.len() && idx != self.list.active {
                    self.switch(idx);
                }
            }
        } else if let Some(i) = self.row(y) {
            match x {
                ..=36 => {
                    self.drag = Some(Drag { from: i, to: i });
                    SetCapture(self.hwnd);
                }
                37..=65 => {
                    let before = self.list.clone();
                    let t = &mut self.list.items()[i];
                    t.done = !t.done;
                    self.changed(before);
                }
                MOVE_X.. => {
                    self.menu(Some(i), true);
                }
                PLAY_X.. if self.list.tasks()[i].script.is_some() => self.run_script(i),
                _ if self.list.tasks()[i].link.is_some() => self.open_link(i),
                _ => self.start(Mode::Edit(i)),
            }
        }
    }
    unsafe fn switch(&mut self, i: usize) {
        let before = self.list.clone();
        self.list.active = i;
        self.offset = 0;
        self.changed(before);
    }
    unsafe fn tray(&self, action: u32) {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.art.icon("app"),
            ..Default::default()
        };
        let tip = wide("桌边清单");
        n.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(action, &n);
    }
}

unsafe fn track(h: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: h,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut t);
}
unsafe extern "system" fn edit_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    _: usize,
    parent: usize,
) -> isize {
    match m {
        WM_IME_STARTCOMPOSITION => COMPOSING.set(true),
        WM_IME_ENDCOMPOSITION => COMPOSING.set(false),
        WM_PAINT if GetWindowTextLengthW(h) == 0 && GetFocus() != h => {
            let result = DefSubclassProc(h, m, w, l);
            let dc = GetDC(h);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let old = SelectObject(dc, SendMessageW(h, WM_GETFONT, 0, 0) as HFONT);
            SetTextColor(dc, 0x89978a);
            SetBkMode(dc, TRANSPARENT as i32);
            DrawTextW(
                dc,
                w!("添加任务"),
                -1,
                &mut r,
                DT_LEFT | DT_SINGLELINE | DT_VCENTER,
            );
            SelectObject(dc, old);
            ReleaseDC(h, dc);
            return result;
        }
        WM_SETFOCUS => {
            InvalidateRect(h, null(), 1);
            InvalidateRect(parent as HWND, null(), 0);
        }
        WM_MOUSEMOVE => {
            track(h);
            KillTimer(parent as HWND, LEAVE);
        }
        WM_KILLFOCUS | WM_MOUSELEAVE => {
            if m == WM_KILLFOCUS {
                COMPOSING.set(false);
            }
            InvalidateRect(h, null(), 1);
            InvalidateRect(parent as HWND, null(), 0);
            PostMessageW(parent as HWND, CHECK_LEAVE, 0, 0);
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_ACTIVATE {
        if w as u16 == 0 {
            PostMessageW(h, CHECK_LEAVE, 0, 0);
        } else if l != 0 {
            PREVIOUS.set(l as HWND);
        }
    }
    if m == WM_ERASEBKGND {
        return 1;
    }
    if m == WM_CLOSE {
        PostQuitMessage(0);
        return 0;
    }
    if m == WM_CTLCOLOREDIT {
        SetTextColor(w as HDC, paint::ink());
        SetBkColor(w as HDC, 0xffffff);
        return GetStockObject(WHITE_BRUSH) as isize;
    }
    let handled = APP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(a) = guard.as_mut() else {
            return false;
        };
        let x = (l as i16 as i32) * 96 / a.art.dpi;
        let y = ((l >> 16) as i16 as i32) * 96 / a.art.dpi;
        match m {
            WM_PAINT => a.paint(),
            WM_NOTIFY if a.action_tip(l) => return true,
            WM_MOUSEMOVE => a.mouse(x, y),
            WM_MOUSELEAVE | CHECK_LEAVE => a.check_leave(),
            WM_TIMER => a.timer(w),
            WM_LBUTTONDOWN => a.click(x, y),
            WM_LBUTTONUP => {
                if let Some(d) = a.drag.take() {
                    ReleaseCapture();
                    if d.from != d.to {
                        let before = a.list.clone();
                        a.list.reorder(d.from, d.to);
                        a.changed(before);
                    }
                    a.refresh();
                    a.check_leave();
                }
            }
            WM_CAPTURECHANGED => {
                a.drag = None;
                a.refresh();
            }
            WM_RBUTTONUP => a.menu(if a.opened { a.row(y) } else { None }, false),
            WM_MOUSEWHEEL => {
                let delta = ((w >> 16) as i16).signum() as isize;
                a.offset = a
                    .offset
                    .saturating_add_signed(-delta)
                    .min(a.list.tasks().len().saturating_sub(LIMIT));
                a.refresh();
            }
            WM_HOTKEY | SHOW => a.open(true),
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => a.layout(),
            WM_COMMAND => {
                if w >> 16 == EN_CHANGE as usize {
                    a.refresh();
                }
            }
            TRAY => match l as u32 {
                WM_LBUTTONUP => a.open(true),
                WM_RBUTTONUP => a.menu(None, false),
                _ => {}
            },
            _ if m == a.taskbar => a.tray(NIM_ADD),
            _ => return false,
        }
        true
    });
    if handled {
        0
    } else {
        DefWindowProcW(h, m, w, l)
    }
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let guard = CreateMutexW(null(), 0, w!("Local\\DeskEdge.1"));
        if guard.is_null() {
            alert("无法启动桌边清单。");
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(CLASS, null());
            if !other.is_null() {
                PostMessageW(other, SHOW, 0, 0);
            }
            return;
        }
        let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
            alert("无法定位应用数据目录。");
            return;
        };
        let path = PathBuf::from(dir).join("DeskEdge").join("tasks.json");
        let list = match List::load(&path) {
            Ok(l) => l,
            Err(e) => {
                alert(&format!(
                    "无法读取清单，原文件已保留。可检查同目录下的 tasks.json.bak。\n{}\n{e}",
                    path.display()
                ));
                return;
            }
        };
        let art = Art::new();
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            hIcon: art.icon("app"),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            TITLE,
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if hwnd.is_null() {
            alert("无法创建面板。");
            return;
        }
        let edit = CreateWindowExW(
            0,
            w!("EDIT"),
            null(),
            WS_CHILD | ES_AUTOHSCROLL as u32,
            0,
            0,
            1,
            1,
            hwnd,
            1 as HMENU,
            module,
            null(),
        );
        if edit.is_null() {
            alert("无法创建输入框。");
            return;
        }
        SendMessageW(edit, WM_SETFONT, art.normal as usize, 0);
        SendMessageW(edit, EM_SETLIMITTEXT, 32767, 0);
        SetWindowSubclass(edit, Some(edit_proc), 1, hwnd as usize);
        let hotkey =
            RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'Q' as u32) != 0;
        let mut app = App {
            hwnd,
            edit,
            art,
            list,
            path,
            mode: Mode::Add,
            opened: false,
            pinned: false,
            offset: 0,
            drag: None,
            hot: (-1, -1),
            slide: 0,
            waiting: false,
            hotkey,
            taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
            undo: None,
            tip_text: Vec::new(),
        };
        app.tray(NIM_ADD);
        app.layout();
        app.tips();
        APP.with(|c| c.replace(Some(app)));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && !COMPOSING.get()
                && (msg.hwnd == hwnd || msg.hwnd == edit)
            {
                let key = msg.wParam as u16;
                if key == VK_ESCAPE || key == VK_RETURN {
                    APP.with(|c| c.borrow_mut().as_mut().unwrap().key(key));
                    continue;
                }
                if msg.hwnd == hwnd && key != VK_CONTROL {
                    SetFocus(edit);
                    msg.hwnd = edit;
                }
                if key == b'A' as u16 && GetKeyState(VK_CONTROL as i32) < 0 {
                    SendMessageW(edit, EM_SETSEL, 0, -1);
                    continue;
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let app = APP.with(|c| c.take().unwrap());
        app.tray(NIM_DELETE);
        UnregisterHotKey(hwnd, 1);
        DestroyWindow(hwnd);
        CloseHandle(guard);
    }
}
