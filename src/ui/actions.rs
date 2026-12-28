use super::*;
use crate::model::web_link;
use std::{env, io, path::Path, process::Command};
use windows::{
    core::{Interface, BSTR, VARIANT},
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider,
            CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
            SID_STopLevelBrowser, ShellWindows, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
        },
    },
};
use windows_sys::Win32::{
    System::SystemInformation::GetSystemDirectoryW, UI::Controls::Dialogs::*,
};

// Use Explorer's desktop dispatch so the browser handoff happens in the desktop session.
unsafe fn desktop_shell() -> windows::core::Result<IShellDispatch2> {
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let empty = VARIANT::default();
    let mut hwnd = 0;
    let desktop =
        windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
    let services: IServiceProvider = desktop.cast()?;
    let browser: IShellBrowser = services.QueryService(&SID_STopLevelBrowser)?;
    let view = browser.QueryActiveShellView()?;
    let item: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
    let folder: IShellFolderViewDual = item.cast()?;
    folder.Application()?.cast()
}

unsafe fn launch_url(hwnd: HWND, url: &str) -> io::Result<()> {
    let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let result = if let Ok(shell) = init.ok().and_then(|_| desktop_shell()) {
        let empty = VARIANT::default();
        shell
            .ShellExecute(
                &BSTR::from(url),
                &empty,
                &empty,
                &VARIANT::from("open"),
                &VARIANT::from(SW_SHOWNORMAL),
            )
            .map_err(io::Error::other)
    } else {
        // Fall back only if there was no desktop to dispatch to, never after handing off.
        let url = wide(url);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            hwnd,
            lpVerb: w!("open"),
            lpFile: url.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if ShellExecuteExW(&mut info) == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    if init.is_ok() {
        CoUninitialize();
    }
    result
}

fn script_type(path: &Path) -> Result<String, &'static str> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let name = path.to_str().ok_or("脚本路径包含无法保存的字符。")?;
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        || name.contains('"')
        || name.chars().any(char::is_control)
        || name[2..].contains(':')
    {
        return Err("请选择本机磁盘上的脚本文件。");
    }
    match ext.as_str() {
        "bat" | "cmd" if name.contains('%') => Err("批处理文件路径不能包含 %，请重命名后重试。"),
        "bat" | "cmd" | "ps1" | "py" => Ok(ext),
        _ => Err("仅支持 .bat、.cmd、.ps1 和 .py 脚本。"),
    }
}

fn script_command(path: &Path) -> io::Result<Command> {
    let ext = script_type(path).map_err(io::Error::other)?;
    if !path.is_file() {
        return Err(io::Error::other("找不到脚本，请右键任务重新选择文件。"));
    }
    let mut cmd = match ext.as_str() {
        "ps1" => {
            let mut buf = [0; 1024];
            let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
            if len == 0 || len >= buf.len() {
                return Err(io::Error::other("无法定位 Windows 系统目录。"));
            }
            let system = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            let mut cmd = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
            cmd.args(["-NoProfile", "-File"]).arg(path);
            cmd
        }
        "py" => {
            let paths = env::var_os("PATH").unwrap_or_default();
            let python = env::split_paths(&paths)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join("python.exe"))
                .find(|p| p.is_file())
                .ok_or_else(|| io::Error::other("请安装 Python 并将 python.exe 加入 PATH。"))?;
            let mut cmd = Command::new(python);
            cmd.arg(path);
            cmd
        }
        // Rust handles the Windows batch launcher and quoting for .bat and .cmd.
        _ => Command::new(path),
    };
    cmd.current_dir(path.parent().unwrap());
    Ok(cmd)
}

impl App {
    pub(super) unsafe fn choose_script(&self) -> Option<PathBuf> {
        let mut buf = vec![0; 32768];
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrTitle: w!("选择脚本"),
            lpstrFilter: w!("脚本文件 (*.bat;*.cmd;*.ps1;*.py)\0*.bat;*.cmd;*.ps1;*.py\0"),
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_HIDEREADONLY
                | OFN_EXPLORER,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut dialog) == 0 {
            let error = CommDlgExtendedError();
            if error != 0 {
                alert(&format!("无法打开文件选择器（错误 {error}）。"));
            }
            return None;
        }
        let end = buf.iter().position(|&c| c == 0)?;
        let Ok(name) = String::from_utf16(&buf[..end]) else {
            alert("无法读取脚本路径。");
            return None;
        };
        let path = PathBuf::from(name);
        if let Err(e) = script_type(&path) {
            alert(e);
            return None;
        }
        Some(path)
    }

    pub(super) unsafe fn open_link(&mut self, i: usize) {
        let Some(url) = &self.list.tasks()[i].link else {
            return;
        };
        if !web_link(url) {
            alert("网址无效，请右键任务编辑链接。");
            return;
        }
        // COM cannot call out during synchronous input. Capture the URL, not the row index.
        if self.pending_link.is_none() {
            if PostMessageW(self.hwnd, OPEN_LINK, 0, 0) == 0 {
                alert(&format!("无法打开链接。\n{}", io::Error::last_os_error()));
                return;
            }
            self.pending_link = Some(url.clone());
        }
    }

    pub(super) unsafe fn launch_pending_link(&mut self) {
        let Some(url) = self.pending_link.take() else {
            return;
        };
        match launch_url(self.hwnd, &url) {
            Ok(()) => self.fold_after_external(),
            Err(error) => alert(&format!(
                "无法打开链接，请检查默认浏览器或网址。\n{url}\n{error}"
            )),
        }
    }

    pub(super) unsafe fn run_script(&mut self, i: usize) {
        let Some(path) = &self.list.tasks()[i].script else {
            return;
        };
        let prompt = format!(
            "仅运行你信任的脚本。确定运行以下文件？\n\n{}",
            path.display()
        );
        if MessageBoxW(
            self.hwnd,
            wide(&prompt).as_ptr(),
            TITLE,
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
        {
            if let Err(e) = script_command(path).and_then(|mut cmd| cmd.spawn()) {
                alert(&format!("无法启动脚本。\n{e}"));
            }
        }
        self.check_leave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_paths_are_files_not_command_lines() {
        for ext in ["CMD", "bat", "ps1", "py"] {
            let path = format!(r"C:\我的工具\日常 任务.{ext}");
            assert!(script_type(Path::new(&path)).is_ok());
        }
        for path in [
            r"tool.ps1",
            r"\\server\share\run.cmd",
            r"C:\run.exe",
            r"C:\run.py --flag",
            r"C:\%TEMP%\run.bat",
            r"C:\run.txt:other.cmd",
        ] {
            assert!(script_type(Path::new(path)).is_err());
        }
    }
}
