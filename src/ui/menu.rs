use super::*;
use crate::model::{local_date, Task};
use windows_sys::Win32::System::Registry::*;

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("DeskEdge");
const HOVERS: [u32; 5] = [0, 100, 200, 350, 600];
const LEAVES: [u32; 4] = [200, 450, 800, 1500];

unsafe fn startup() -> bool {
    let mut bytes = 0;
    RegGetValueW(
        HKEY_CURRENT_USER,
        RUN,
        NAME,
        RRF_RT_REG_SZ,
        null_mut(),
        null_mut(),
        &mut bytes,
    ) == 0
}
unsafe fn toggle_startup() {
    let result = if startup() {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
    } else {
        let Ok(path) = std::env::current_exe() else {
            alert("无法获取程序路径。");
            return;
        };
        let command = wide(&format!("\"{}\"", path.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ,
            command.as_ptr().cast(),
            (command.len() * 2) as u32,
        )
    };
    if result != 0 {
        alert(&format!(
            "无法更改开机启动。\n{}",
            std::io::Error::from_raw_os_error(result as i32)
        ))
    }
}
unsafe fn item(menu: HMENU, id: usize, s: &str, checked: bool) {
    AppendMenuW(
        menu,
        if checked { MF_CHECKED } else { MF_STRING },
        id,
        wide(&s.replace('&', "&&")).as_ptr(),
    );
}
unsafe fn sub(menu: HMENU, s: &str, child: HMENU) {
    AppendMenuW(menu, MF_POPUP, child as usize, wide(s).as_ptr());
}
unsafe fn sep(menu: HMENU) {
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
}

impl App {
    unsafe fn groups(&self, menu: HMENU, moving: bool) {
        for (i, g) in self.list.groups.iter().enumerate() {
            if moving && i == self.list.active {
                continue;
            }
            item(
                menu,
                100 + i,
                &format!("{}  ({})", g.name, self.list.count(i)),
                i == self.list.active,
            );
        }
        if !moving {
            sep(menu);
            item(menu, 10, "新建分组", false);
            item(menu, 11, "重命名当前分组", false);
            if self.list.groups.len() > 1 && self.list.tasks().is_empty() {
                item(menu, 12, "删除当前空分组", false);
            }
        }
    }
    unsafe fn settings(&self, m: HMENU) {
        item(
            m,
            1,
            if self.hotkey {
                "打开清单\tCtrl+Alt+Q"
            } else {
                "打开清单（快捷键已被占用）"
            },
            false,
        );
        if self.mode == Mode::Add {
            item(m, 8, "从脚本新建任务…", false);
            let groups = CreatePopupMenu();
            self.groups(groups, false);
            sub(m, "分组管理", groups);
            if self.undo.is_some() {
                item(m, 2, "撤销上一步", false);
            }
            if self.list.tasks().iter().any(Task::can_clear) {
                item(m, 3, "清除本组已完成任务", false);
            }
        }
        sep(m);
        let theme = CreatePopupMenu();
        for (id, label, value) in [
            (230, "跟随系统", Theme::System),
            (231, "浅色", Theme::Light),
            (232, "深色（夜间模式）", Theme::Dark),
        ] {
            item(theme, id, label, self.list.theme == value);
        }
        sub(m, "外观", theme);
        let position = CreatePopupMenu();
        for (i, label) in ["顶部靠左", "顶部居中", "顶部靠右"].iter().enumerate() {
            item(
                position,
                200 + i,
                label,
                self.list.position as usize == i * 50,
            );
        }
        sub(m, "停靠位置", position);
        let hover = CreatePopupMenu();
        for (i, d) in HOVERS.iter().enumerate() {
            item(hover, 210 + i, &format!("{d} 毫秒"), self.list.delay == *d);
        }
        sub(m, "悬停展开", hover);
        let leave = CreatePopupMenu();
        for (i, d) in LEAVES.iter().enumerate() {
            item(leave, 220 + i, &format!("{d} 毫秒"), self.list.leave == *d);
        }
        sub(m, "移开收起", leave);
        item(m, 4, "收起时只显示细线", self.list.compact);
        item(m, 5, "开机启动", startup());
        sep(m);
        item(m, 6, "打开数据文件夹", false);
        item(m, 7, "退出桌边清单", false);
    }
    pub(super) unsafe fn menu(&mut self, row: Option<usize>, mut quick: bool) {
        self.check_date();
        self.cancel_hover();
        KillTimer(self.hwnd, LEAVE);
        let row = row.filter(|_| self.mode == Mode::Add);
        let m = CreatePopupMenu();
        if let Some(i) = row {
            if self.list.groups.len() == 1 {
                quick = false;
            }
            if quick {
                self.groups(m, true)
            } else {
                let task = &self.list.tasks()[i];
                if task.link.is_some() {
                    item(m, 29, "打开链接", false);
                }
                item(m, 20, "编辑标题", false);
                if task.link.is_some() {
                    item(m, 24, "编辑链接…", false);
                    item(m, 25, "移除链接", false);
                } else {
                    item(m, 24, "添加链接…", false);
                }
                if task.script.is_some() {
                    item(m, 26, "更换脚本…", false);
                    item(m, 27, "解除脚本关联", false);
                } else {
                    item(m, 26, "关联脚本…", false);
                }
                item(m, 28, "每天自动重置", task.daily_reset);
                sep(m);
                if self.list.groups.len() > 1 {
                    let groups = CreatePopupMenu();
                    self.groups(groups, true);
                    sub(m, "移动到", groups);
                }
                item(m, 21, "移到最上方", false);
                item(m, 22, "移到最下方", false);
                sep(m);
                item(m, 23, "删除任务", false);
            }
        } else if quick && self.mode == Mode::Add {
            self.groups(m, false)
        } else {
            self.settings(m)
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(self.hwnd);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            self.hwnd,
            null(),
        ) as usize;
        DestroyMenu(m);
        PostMessageW(self.hwnd, WM_NULL, 0, 0);
        PostMessageW(self.hwnd, CHECK_LEAVE, 0, 0);
        let before = self.list.clone();
        match id {
            1 => return self.open(true),
            2 => {
                if let Some(old) = self.undo.take() {
                    self.list = old;
                    self.offset = 0;
                } else {
                    return;
                }
            }
            3 => {
                if MessageBoxW(
                    self.hwnd,
                    w!("清除当前分组内的已完成任务？每天自动重置的任务将保留。"),
                    TITLE,
                    MB_OKCANCEL | MB_DEFBUTTON2,
                ) != IDOK
                {
                    return;
                }
                self.list.items().retain(|t| !t.can_clear());
            }
            4 => self.list.compact = !self.list.compact,
            5 => return toggle_startup(),
            6 => {
                let folder = self.path.parent().unwrap();
                if let Err(e) = std::fs::create_dir_all(folder) {
                    alert(&e.to_string());
                    return;
                }
                ShellExecuteW(
                    self.hwnd,
                    w!("open"),
                    wide(&folder.to_string_lossy()).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
                return;
            }
            7 => {
                if self.text().is_empty()
                    || MessageBoxW(
                        self.hwnd,
                        w!("尚有未提交的输入，确认退出？"),
                        TITLE,
                        MB_YESNO | MB_DEFBUTTON2,
                    ) == IDYES
                {
                    PostQuitMessage(0);
                }
                return;
            }
            8 => {
                let Some(path) = self.choose_script() else {
                    return;
                };
                let title = path.file_name().unwrap().to_string_lossy().into_owned();
                self.list.items().insert(
                    0,
                    Task {
                        title,
                        script: Some(path),
                        ..Task::default()
                    },
                );
                self.offset = 0;
                self.open(false);
            }
            10 | 11 => return self.start(Mode::Group(id == 10)),
            12 => {
                self.list.groups.remove(self.list.active);
                self.list.active = 0;
            }
            20..=29 => {
                let Some(i) = row else { return };
                match id {
                    20 => return self.start(Mode::Edit(i)),
                    21 => {
                        self.list.reorder(i, 0);
                        self.offset = 0;
                    }
                    22 => {
                        self.list.reorder(i, self.list.tasks().len() - 1);
                        self.offset = self.list.tasks().len().saturating_sub(LIMIT);
                    }
                    23 => {
                        self.list.items().remove(i);
                    }
                    24 => return self.start(Mode::Link(i)),
                    25 => self.list.items()[i].link = None,
                    26 => {
                        let Some(path) = self.choose_script() else {
                            return;
                        };
                        self.list.items()[i].script = Some(path);
                    }
                    27 => self.list.items()[i].script = None,
                    28 => {
                        let task = &mut self.list.items()[i];
                        task.set_daily_reset(!task.daily_reset, local_date());
                    }
                    29 => return self.open_link(i),
                    _ => return,
                }
            }
            100..=119 => {
                if let Some(i) = row {
                    self.list.transfer(i, id - 100)
                } else {
                    return self.switch(id - 100);
                }
            }
            200..=202 => self.list.position = (id - 200) as u32 * 50,
            210..=214 => self.list.delay = HOVERS[id - 210],
            220..=223 => self.list.leave = LEAVES[id - 220],
            230 => return self.set_theme(Theme::System),
            231 => return self.set_theme(Theme::Light),
            232 => return self.set_theme(Theme::Dark),
            _ => return,
        }
        self.changed(before);
    }
}
