use super::*;
use std::cell::Cell;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

pub(super) struct Palette {
    pub dark: bool,
    pub paper: u32,
    pub ink: u32,
    pub muted: u32,
    pub surface: u32,
    pub selected: u32,
    pub accent: u32,
    pub line: u32,
    pub border: u32,
    pub scroll: u32,
}

const LIGHT: Palette = Palette {
    dark: false,
    paper: 0xffffff,
    ink: 0x222a2a,
    muted: 0x697374,
    surface: 0xf2f6f5,
    selected: 0xe1f3ec,
    accent: 0x087961,
    line: 0xe6edeb,
    border: 0xd5dfdc,
    scroll: 0xbacac6,
};
const DARK: Palette = Palette {
    dark: true,
    paper: 0x202326,
    ink: 0xf0f3f2,
    muted: 0xa6b1b1,
    surface: 0x2c3034,
    selected: 0x23463e,
    accent: 0x67d6b3,
    line: 0x3c4346,
    border: 0x41484a,
    scroll: 0x606d70,
};

// WM_CTLCOLOREDIT can run synchronously while the parent already borrows APP.
thread_local! {
    static COLORS: Cell<&'static Palette> = const { Cell::new(&LIGHT) };
}

pub(super) fn colors() -> &'static Palette {
    COLORS.get()
}

pub(super) fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}

fn windows_dark() -> bool {
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        ) == ERROR_SUCCESS
            && light == 0
    }
}

impl App {
    pub(super) unsafe fn apply_theme(&self) {
        let dark = match self.list.theme {
            Theme::System => windows_dark(),
            Theme::Light => false,
            Theme::Dark => true,
        };
        COLORS.set(if dark { &DARK } else { &LIGHT });
        InvalidateRect(self.edit, null(), 1);
        self.refresh();
    }

    pub(super) unsafe fn set_theme(&mut self, theme: Theme) {
        if theme == self.list.theme {
            return;
        }
        let previous = self.list.theme;
        self.list.theme = theme;
        if let Err(e) = self.list.save(&self.path) {
            self.list.theme = previous;
            alert(&format!("无法保存主题。\n{e}"));
            return;
        }
        // Switching appearance must not consume the user's last task undo.
        if let Some(undo) = &mut self.undo {
            undo.theme = theme;
        }
        self.apply_theme();
    }
}
