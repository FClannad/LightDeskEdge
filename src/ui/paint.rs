use super::*;
use windows_sys::Win32::UI::Controls::{
    NMHDR, NMTTDISPINFOW, TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
    TTN_GETDISPINFOW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};

fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
pub(super) fn ink() -> u32 {
    rgb(0x213b37)
}
const GREEN: u32 = 0x10735f;
const MINT: u32 = 0xe4f4ef;
const DARK: u32 = 0x213b37;
const MUTED: u32 = 0x627570;
const LINE: u32 = 0xe6eeeb;
const LINK: u32 = 0x1766ad;
const WHITE: u32 = 0xffffff;

pub(super) struct Art {
    pub dpi: i32,
    pub normal: HFONT,
    bold: HFONT,
    strike: HFONT,
    small: HFONT,
    icons: Vec<(&'static str, HICON)>,
}
impl Art {
    pub fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
    pub fn icon(&self, s: &str) -> HICON {
        self.icons
            .iter()
            .find(|i| i.0 == s)
            .map_or(null_mut(), |i| i.1)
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
        let mut icons = Vec::new();
        macro_rules! load {($($s:literal),*)=>{$({
            let data=include_bytes!(concat!("../../assets/",$s,".png"));
            let size=if $s=="app"{32}else if $s=="empty"{26}else{18};
            let n=(size*dpi+48)/96;
            icons.push(($s,CreateIconFromResourceEx(data.as_ptr(),data.len() as u32,1,0x30000,n,n,0)));
        })*}}
        load!(
            "app", "pin", "active", "fold", "menu", "plus", "ok", "box", "done", "drag", "move",
            "logo", "down", "empty", "link", "play"
        );
        Self {
            dpi,
            normal: font(15, false, false),
            bold: font(14, true, false),
            strike: font(15, false, true),
            small: font(13, false, false),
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
            for (_, h) in &self.icons {
                DestroyIcon(*h);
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
        let n = self.art.px(12);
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
}
impl App {
    pub(super) unsafe fn tips(&self) {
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
        for (x, s) in [
            (218, w!("切换或管理分组")),
            (258, w!("设置与更多操作")),
            (293, w!("固定或取消固定")),
            (325, w!("收起清单")),
        ] {
            let tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                hwnd: self.hwnd,
                uId: x as usize,
                uFlags: TTF_SUBCLASS,
                rect: RECT {
                    left: self.px(x),
                    right: self.px(x + 32),
                    top: self.px(10),
                    bottom: self.px(49),
                },
                lpszText: s.cast_mut(),
                ..Default::default()
            };
            SendMessageW(tip, TTM_ADDTOOLW, 0, &tool as *const _ as isize);
        }
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, 0, self.px(380) as isize);
        for slot in 0..LIMIT {
            let top = TOP + slot as i32 * ROW;
            for (part, left, right) in [(0, 66, PLAY_X), (1, PLAY_X, MOVE_X)] {
                let tool = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as u32,
                    hwnd: self.hwnd,
                    uId: 1 + slot * 2 + part,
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
    }
    pub(super) unsafe fn action_tip(&mut self, l: isize) -> bool {
        let Some(header) = (l as *const NMHDR).as_ref() else {
            return false;
        };
        if header.code != TTN_GETDISPINFOW || !(1..=LIMIT * 2).contains(&header.idFrom) {
            return false;
        }
        let part = header.idFrom - 1;
        let Some(task) = self.list.tasks().get(self.offset + part / 2) else {
            return false;
        };
        if self.mode != Mode::Add || !self.opened {
            return false;
        }
        self.tip_text = match (&task.script, &task.link) {
            (Some(path), _) if part % 2 == 1 => wide(&format!("运行脚本：{}", path.display())),
            (_, Some(url)) => wide(url),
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
        } else {
            c.fill(0, 0, 134, 27, 0x146d5d);
            if !self.list.compact {
                c.icon("logo", 12, 5, 17);
                let i = self.list.active;
                c.text(
                    &self.list.groups[i].name,
                    c.rect(35, 0, 51, 26),
                    self.art.small,
                    WHITE,
                    DT_LEFT,
                );
                c.text(
                    &format!("{} 项", self.list.count(i)),
                    c.rect(83, 0, 41, 26),
                    self.art.small,
                    WHITE,
                    DT_RIGHT,
                );
            }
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
        let active = self.list.active;
        c.fill(0, 0, WIDTH, h, 0xcdded9);
        c.round(1, 0, WIDTH - 2, h - 1, WHITE);
        c.fill(0, 0, WIDTH, 3, GREEN);
        if self.mode == Mode::Add {
            for (slot, i) in [0, active.max(1)].into_iter().enumerate() {
                if i >= self.list.groups.len() {
                    continue;
                }
                let x = 14 + slot as i32 * 101;
                if active == i {
                    c.round(x, 14, 96, 32, MINT);
                }
                let color = if active == i { GREEN } else { MUTED };
                c.text(
                    &self.list.groups[i].name,
                    c.rect(x + 9, 14, 55, 32),
                    a.bold,
                    color,
                    DT_LEFT,
                );
                c.text(
                    &self.list.count(i).to_string(),
                    c.rect(x + 63, 14, 24, 32),
                    a.small,
                    color,
                    DT_RIGHT,
                );
            }
            c.icon("down", 223, 21, 18);
        } else {
            let label = match self.mode {
                Mode::Group(true) => "新建分组",
                Mode::Group(false) => "重命名分组",
                Mode::Link(_) => "任务链接 (HTTP/HTTPS)",
                _ => "编辑任务",
            };
            c.text(label, c.rect(20, 14, 232, 32), a.bold, GREEN, DT_LEFT);
        }
        for (x, s) in [
            (266, "menu"),
            (299, if self.pinned { "active" } else { "pin" }),
            (332, "fold"),
        ] {
            if s == "active" {
                c.round(x - 6, 15, 30, 30, MINT);
            } else if (x - 6..x + 24).contains(&self.hot.0) && self.hot.1 < 48 {
                c.round(x - 6, 15, 30, 30, 0xf0f5f3);
            }
            c.icon(s, x, 21, 18);
        }
        c.fill(16, 55, 332, 1, LINE);
        let tasks = self.list.tasks();
        if tasks.is_empty() {
            c.icon("empty", 169, 71, 26);
            c.text(
                "暂无任务",
                c.rect(0, 101, WIDTH, 27),
                a.small,
                MUTED,
                DT_CENTER,
            );
        }
        for (i, t) in tasks.iter().enumerate().skip(self.offset).take(LIMIT) {
            let y = TOP + (i - self.offset) as i32 * ROW;
            let hover = self.row(self.hot.1) == Some(i);
            if matches!(self.mode, Mode::Edit(j) | Mode::Link(j) if j == i)
                || self.drag.is_some_and(|d| d.to == i)
            {
                c.round(10, y + 1, 344, 40, MINT)
            } else if hover {
                c.round(10, y + 1, 344, 40, 0xf4f8f7)
            }
            c.icon("drag", 15, y + 13, 16);
            c.icon(if t.done { "done" } else { "box" }, 39, y + 11, 20);
            let mut right = MOVE_X;
            if t.script.is_some() {
                right = PLAY_X;
                c.icon("play", PLAY_X + 7, y + 12, 18);
            }
            if t.link.is_some() {
                right -= 26;
                c.icon("link", right + 4, y + 13, 16);
            }
            c.text(
                &t.title,
                c.rect(69, y, right - 69, ROW),
                if t.done { a.strike } else { a.normal },
                if t.done {
                    0x83938f
                } else if t.link.is_some() {
                    LINK
                } else {
                    DARK
                },
                DT_LEFT,
            );
            if self.list.groups.len() > 1 {
                c.icon("move", 320, y + 12, 18);
            }
            if i + 1 < tasks.len() {
                c.fill(39, y + ROW - 1, 304, 1, LINE);
            }
        }
        if tasks.len() > LIMIT {
            let len = (ROW * LIMIT as i32 * LIMIT as i32 / tasks.len() as i32).max(16);
            let y = TOP
                + ((ROW * LIMIT as i32 - len) as usize * self.offset / (tasks.len() - LIMIT))
                    as i32;
            c.fill(356, y, 3, len, 0xc8d8d4);
        }
        c.round(
            16,
            h - 58,
            332,
            42,
            if GetFocus() == self.edit {
                GREEN
            } else {
                0xd2dfdb
            },
        );
        c.round(17, h - 57, 330, 40, WHITE);
        c.round(310, h - 53, 32, 32, GREEN);
        c.icon(
            if self.mode == Mode::Add { "plus" } else { "ok" },
            317,
            h - 46,
            18,
        );
    }
}
