use super::*;
use windows_sys::Win32::UI::Controls::{
    NMHDR, NMTTDISPINFOW, TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
    TTN_GETDISPINFOW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};

pub(super) struct Art {
    pub dpi: i32,
    pub normal: HFONT,
    bold: HFONT,
    strike: HFONT,
    small: HFONT,
    icons: Vec<(&'static str, HICON, HICON)>,
}
impl Art {
    pub fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    pub fn icon(&self, s: &str) -> HICON {
        self.icons
            .iter()
            .find(|i| i.0 == s)
            .map_or(null_mut(), |i| if colors().dark { i.2 } else { i.1 })
    }
    pub unsafe fn new() -> Self {
        let dpi = GetDpiForSystem() as i32;
        let font = |n: i32, bold: bool, strike: bool| {
            CreateFontW(
                -(n * dpi + 48) / 96,
                0,
                0,
                0,
                if bold { 600 } else { 400 },
                0,
                0,
                strike as u32,
                1,
                0,
                0,
                5,
                0,
                w!("Microsoft YaHei UI"),
            )
        };
        let load_png = |data: &[u8], size: i32| {
            let n = (size * dpi + 48) / 96;
            CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x30000, n, n, 0)
        };
        let app = load_png(include_bytes!("../../assets/app.png"), 32);
        let mut icons = vec![
            ("app", app, app),
            (
                "theme",
                load_png(include_bytes!("../../assets/sun.png"), 20),
                load_png(include_bytes!("../../assets/moon.png"), 20),
            ),
        ];
        macro_rules! load {($($s:literal => $size:literal),*)=>{$(
            icons.push(($s,
                load_png(include_bytes!(concat!("../../assets/",$s,".png")), $size),
                load_png(include_bytes!(concat!("../../assets/night-",$s,".png")), $size)));
        )*}}
        load!(
            "pin" => 17, "active" => 17, "fold" => 17, "menu" => 17,
            "plus" => 17, "send" => 16, "box" => 18, "done" => 18, "drag" => 13,
            "move" => 16, "down" => 14, "empty" => 24, "link" => 14, "play" => 19
        );
        Self {
            dpi,
            normal: font(13, false, false),
            bold: font(16, true, false),
            strike: font(13, false, true),
            small: font(12, false, false),
            icons,
        }
    }
}
impl Drop for Art {
    fn drop(&mut self) {
        unsafe {
            for f in [self.normal, self.bold, self.strike, self.small] {
                DeleteObject(f);
            }
            for (_, h, dark) in &self.icons {
                DestroyIcon(*h);
                if h != dark {
                    DestroyIcon(*dark);
                }
            }
        }
    }
}

struct Canvas<'a> {
    dc: HDC,
    art: &'a Art,
}
impl Canvas<'_> {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.art.px(x),
            top: self.art.px(y),
            right: self.art.px(x + w),
            bottom: self.art.px(y + h),
        }
    }
    unsafe fn fill(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        SetDCBrushColor(self.dc, rgb(c));
        FillRect(self.dc, &self.rect(x, y, w, h), GetStockObject(DC_BRUSH));
    }
    unsafe fn round(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let r = self.rect(x, y, w, h);
        let n = self.art.px(12.min(w).min(h));
        SetDCBrushColor(self.dc, rgb(c));
        RoundRect(self.dc, r.left, r.top, r.right + 1, r.bottom + 1, n, n);
    }
    unsafe fn icon(&self, s: &str, x: i32, y: i32, n: i32) {
        let size = self.art.px(n);
        DrawIconEx(
            self.dc,
            self.art.px(x),
            self.art.px(y),
            self.art.icon(s),
            size,
            size,
            0,
            null_mut(),
            DI_NORMAL,
        );
    }
    unsafe fn text(&self, s: &str, r: RECT, font: HFONT, color: u32, align: u32) {
        let mut r = r;
        SelectObject(self.dc, font);
        SetTextColor(self.dc, rgb(color));
        DrawTextW(
            self.dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | align,
        );
    }
    unsafe fn width(&self, s: &str, font: HFONT) -> i32 {
        SelectObject(self.dc, font);
        let mut size = SIZE::default();
        let text = wide(s);
        GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
        (size.cx * 96 + self.art.dpi - 1) / self.art.dpi
    }

    unsafe fn progress(&self, done: usize, total: usize) {
        let p = colors();
        let width = WIDTH - 38;
        if (1..=20).contains(&total) {
            for i in 0..total as i32 {
                let left = i * (width + 4) / total as i32;
                let right = (i + 1) * (width + 4) / total as i32 - 4;
                self.round(
                    19 + left,
                    51,
                    right - left,
                    3,
                    if i < done as i32 { p.accent } else { p.line },
                );
            }
        } else {
            self.round(19, 51, width, 3, p.line);
            if done > 0 {
                self.round(
                    19,
                    51,
                    (width as usize * done / total).max(1) as i32,
                    3,
                    p.accent,
                );
            }
        }
    }

    unsafe fn ring(&self, done: usize, total: usize) {
        let p = colors();
        let r = self.rect(11, 6, 15, 15);
        SetDCBrushColor(
            self.dc,
            rgb(if done == total && total > 0 {
                p.accent
            } else {
                p.line
            }),
        );
        Ellipse(self.dc, r.left, r.top, r.right, r.bottom);
        if done > 0 && done < total {
            let angle = std::f64::consts::TAU * done as f64 / total as f64;
            let x = (r.left + r.right) / 2;
            let y = (r.top + r.bottom) / 2;
            SetDCBrushColor(self.dc, rgb(p.accent));
            Pie(
                self.dc,
                r.left,
                r.top,
                r.right,
                r.bottom,
                x + (angle.sin() * 10000.0) as i32,
                y - (angle.cos() * 10000.0) as i32,
                x,
                r.top,
            );
        }
        let inset = self.art.px(2);
        SetDCBrushColor(self.dc, rgb(p.paper));
        Ellipse(
            self.dc,
            r.left + inset,
            r.top + inset,
            r.right - inset,
            r.bottom - inset,
        );
    }
}
impl App {
    pub(super) unsafe fn tips(&self) -> HWND {
        let tip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            self.hwnd,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        for (x, end, s) in [
            (8, THEME_END, w!("切换浅色 / 深色")),
            (THEME_END, GROUP_END, w!("切换或管理分组")),
            (MENU_X, PIN_X, w!("设置与更多操作")),
            (PIN_X, FOLD_X, w!("固定或取消固定")),
            (FOLD_X, WIDTH, w!("收起清单")),
        ] {
            let tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                hwnd: self.hwnd,
                uId: 1000 + x as usize,
                uFlags: TTF_SUBCLASS,
                rect: RECT {
                    left: self.px(x),
                    right: self.px(end),
                    top: self.px(6),
                    bottom: self.px(HEADER),
                },
                lpszText: s.cast_mut(),
                ..Default::default()
            };
            SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
        }
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, self.px(380) as isize);
        for slot in 0..LIMIT {
            let top = TOP + slot as i32 * ROW;
            for (part, left, right) in [
                (0, TITLE_X, LINK_X),
                (1, LINK_X, PLAY_X),
                (4, PLAY_X, MOVE_X),
                (2, MOVE_X, WIDTH),
                (3, 0, DRAG_END),
            ] {
                let tool = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as u32,
                    hwnd: self.hwnd,
                    uId: 1 + slot * 5 + part,
                    uFlags: TTF_SUBCLASS,
                    rect: RECT {
                        left: self.px(left),
                        right: self.px(right),
                        top: self.px(top),
                        bottom: self.px(top + ROW),
                    },
                    // LPSTR_TEXTCALLBACKW: resolve the visible task after scroll or reorder.
                    lpszText: -1isize as *mut u16,
                    ..Default::default()
                };
                SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
            }
        }
        tip
    }
    pub(super) unsafe fn action_tip(&mut self, l: isize) -> bool {
        let Some(header) = (l as *const NMHDR).as_ref() else {
            return false;
        };
        if header.code != TTN_GETDISPINFOW || !(1..=LIMIT * 5).contains(&header.idFrom) {
            return false;
        }
        let part = header.idFrom - 1;
        let Some(task) = self.list.tasks().get(self.offset + part / 5) else {
            return false;
        };
        if !self.opened {
            return false;
        }
        self.tip_text = match (part % 5, &task.script, &task.link) {
            (0 | 1, _, Some(url)) | (4, None, Some(url)) => wide(url),
            _ if self.mode != Mode::Add => return false,
            (3, _, _) => wide("拖动排序"),
            (2, _, _) if self.list.groups.len() > 1 => wide("移动到其他分组"),
            (4, Some(path), _) => wide(&format!("运行脚本：{}", path.display())),
            _ => return false,
        };
        (*(l as *mut NMTTDISPINFOW)).lpszText = self.tip_text.as_mut_ptr();
        true
    }
    pub(super) unsafe fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        let target = BeginPaint(self.hwnd, &mut ps);
        let mut r = RECT::default();
        GetClientRect(self.hwnd, &mut r);
        let dc = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, r.right, r.bottom);
        let old = SelectObject(dc, bitmap);
        SelectObject(dc, GetStockObject(NULL_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetBkMode(dc, TRANSPARENT as i32);
        let c = Canvas { dc, art: &self.art };
        if self.opened {
            self.draw_panel(&c)
        } else if self.list.compact {
            c.fill(0, 0, 104, 4, colors().accent);
        } else {
            let p = colors();
            let i = self.list.active;
            let left = self.list.count(i);
            let total = self.list.tasks().len();
            c.fill(0, 0, 134, 27, p.border);
            c.round(1, -8, 132, 34, p.paper);
            c.ring(total - left, total);
            let name = &self.list.groups[i].name;
            let count = format!(" · {left} 项");
            let w = c
                .width(name, self.art.small)
                .min((82 - c.width(&count, self.art.small)).max(24));
            c.text(name, c.rect(33, 0, w, 26), self.art.small, p.ink, DT_LEFT);
            c.text(
                &count,
                c.rect(33 + w, 0, 82 - w, 26),
                self.art.small,
                p.ink,
                DT_LEFT,
            );
            c.icon("down", 112, 6, 14);
        }
        BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(self.hwnd, &ps);
    }
    unsafe fn draw_panel(&self, c: &Canvas) {
        let h = self.height();
        let a = &self.art;
        let p = colors();
        let active = self.list.active;
        let tasks = self.list.tasks();
        let remaining = self.list.count(active);
        c.fill(0, 0, WIDTH, h, p.border);
        SetDCBrushColor(c.dc, rgb(p.paper));
        let radius = self.px(22);
        RoundRect(
            c.dc,
            self.px(1),
            -radius,
            self.px(WIDTH - 1) + 1,
            self.px(h - 1) + 1,
            radius,
            radius,
        );
        if (0..HEADER).contains(&self.hot.1) && (0..THEME_END).contains(&self.hot.0) {
            c.round(10, 11, 32, 30, p.surface);
        }
        c.icon("theme", 16, 16, 20);
        if self.mode == Mode::Add {
            let name = &self.list.groups[active].name;
            let w = c.width(name, a.bold).min(GROUP_END - THEME_END - 22);
            c.text(name, c.rect(THEME_END, 10, w, 32), a.bold, p.ink, DT_LEFT);
            c.icon("down", THEME_END + w + 5, 19, 14);
            let count = if tasks.is_empty() {
                String::new()
            } else if remaining == 0 {
                "全部完成".to_string()
            } else {
                format!("还剩 {remaining} 项")
            };
            c.text(
                &count,
                c.rect(GROUP_END, 11, MENU_X - GROUP_END - 4, 30),
                a.small,
                p.muted,
                DT_RIGHT,
            );
        } else {
            let label = match self.mode {
                Mode::Group(true) => "新建分组",
                Mode::Group(false) => "重命名分组",
                Mode::Link(_) => "任务链接 (HTTP/HTTPS)",
                _ => "编辑任务",
            };
            c.text(
                label,
                c.rect(THEME_END, 10, MENU_X - THEME_END, 32),
                a.bold,
                p.ink,
                DT_LEFT,
            );
        }
        for (x, s) in [
            (MENU_X, "menu"),
            (PIN_X, if self.pinned { "active" } else { "pin" }),
            (FOLD_X, "fold"),
        ] {
            if s == "active" {
                c.round(x + 1, 11, 30, 30, p.selected);
            } else if (x..x + 32).contains(&self.hot.0) && self.hot.1 < HEADER {
                c.round(x + 1, 11, 30, 30, p.surface);
            }
            c.icon(s, x + 8, 18, 17);
        }
        c.progress(tasks.len() - remaining, tasks.len());
        if tasks.is_empty() {
            c.icon("empty", 170, 74, 24);
            c.text(
                "暂无任务",
                c.rect(0, 101, WIDTH, 27),
                a.small,
                p.muted,
                DT_CENTER,
            );
        }
        for (i, t) in tasks.iter().enumerate().skip(self.offset).take(LIMIT) {
            let y = TOP + (i - self.offset) as i32 * ROW;
            let hover = self.mode == Mode::Add && self.row(self.hot.1) == Some(i);
            if matches!(self.mode, Mode::Edit(j) | Mode::Link(j) if j == i)
                || self.drag.is_some_and(|d| d.to == i)
            {
                c.round(6, y + 1, WIDTH - 12, ROW - 2, p.selected)
            } else if hover {
                c.round(6, y + 1, WIDTH - 12, ROW - 2, p.surface)
            }
            if hover {
                c.icon("drag", 6, y + 13, 13);
                if self.list.groups.len() > 1 {
                    c.icon("move", MOVE_X + 8, y + 11, 16);
                }
            }
            c.icon(if t.done { "done" } else { "box" }, 23, y + 10, 18);
            let right = if t.link.is_some() {
                LINK_X - 20
            } else if t.script.is_some() {
                PLAY_X - 4
            } else {
                MOVE_X - 4
            };
            if t.script.is_some() {
                c.icon("play", PLAY_X + 6, y + 10, 19);
            }
            let font = if t.done { a.strike } else { a.normal };
            if t.link.is_some() {
                c.icon("link", LINK_X + 7, y + 12, 14);
            }
            c.text(
                &t.title,
                c.rect(TITLE_X, y, right - TITLE_X, ROW),
                font,
                if t.done { p.muted } else { p.ink },
                DT_LEFT,
            );
        }
        if tasks.len() > LIMIT {
            let len = (ROW * LIMIT as i32 * LIMIT as i32 / tasks.len() as i32).max(16);
            let y = TOP
                + ((ROW * LIMIT as i32 - len) as usize * self.offset / (tasks.len() - LIMIT))
                    as i32;
            c.fill(358, y, 3, len, p.scroll);
        }
        let focused = GetFocus() == self.edit;
        c.round(
            15,
            h - 53,
            334,
            38,
            if focused { p.accent } else { p.surface },
        );
        c.round(16, h - 52, 332, 36, p.surface);
        c.icon(
            if matches!(self.mode, Mode::Link(_)) {
                "link"
            } else {
                "plus"
            },
            26,
            h - 42,
            17,
        );
        if GetWindowTextLengthW(self.edit) > 0 {
            c.round(314, h - 48, 28, 28, p.accent);
            c.icon("send", 320, h - 42, 16);
        }
    }
}
