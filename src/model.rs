use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Networking::WinHttp::{WinHttpCrackUrl, URL_COMPONENTS};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct Task {
    pub title: String,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<PathBuf>,
}

pub fn web_link(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || rest.is_empty()
        || rest.starts_with(['/', '?', '#'])
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\'))
    {
        return false;
    }
    let url: Vec<_> = s.encode_utf16().chain([0]).collect();
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: 1,
        ..Default::default()
    };
    unsafe { WinHttpCrackUrl(url.as_ptr(), 0, 0, &mut parts) != 0 && parts.dwHostNameLength > 0 }
}

impl Task {
    pub fn from_input(input: &str) -> Self {
        let input = input.trim();
        let (title, tail) = input
            .rsplit_once(char::is_whitespace)
            .unwrap_or((input, input));
        let link = web_link(tail).then(|| tail.to_owned());
        Self {
            title: if link.is_some() {
                title.trim_end()
            } else {
                input
            }
            .to_owned(),
            link,
            ..Self::default()
        }
    }

    pub fn set_link(&mut self, url: &str) -> Result<(), &'static str> {
        if !web_link(url) {
            return Err("请输入以 https:// 或 http:// 开头的完整网址。");
        }
        if self.link.as_deref() == Some(self.title.as_str()) {
            self.title = url.to_owned();
        }
        self.link = Some(url.to_owned());
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Group {
    pub name: String,
    pub tasks: Vec<Task>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct List {
    pub groups: Vec<Group>,
    pub active: usize,
    pub delay: u32,
    pub leave: u32,
    pub position: u32,
    pub compact: bool,
}

impl Default for List {
    fn default() -> Self {
        Self {
            groups: ["今天", "稍后"]
                .map(|name| Group {
                    name: name.into(),
                    tasks: vec![],
                })
                .into(),
            active: 0,
            delay: 200,
            leave: 450,
            position: 50,
            compact: false,
        }
    }
}
impl List {
    pub fn tasks(&self) -> &[Task] {
        &self.groups[self.active].tasks
    }
    pub fn items(&mut self) -> &mut Vec<Task> {
        &mut self.groups[self.active].tasks
    }
    pub fn count(&self, group: usize) -> usize {
        self.groups[group].tasks.iter().filter(|t| !t.done).count()
    }
    pub fn rename(&mut self, new: bool, name: &str) -> Result<(), &'static str> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 12 {
            return Err("分组名称需要 1 到 12 个字。");
        }
        if self
            .groups
            .iter()
            .enumerate()
            .any(|(i, g)| (new || i != self.active) && g.name == name)
        {
            return Err("已有同名分组。");
        }
        if new {
            if self.groups.len() >= 20 {
                return Err("最多可建 20 个分组。");
            }
            self.active = self.groups.len();
            self.groups.push(Group {
                name: name.into(),
                tasks: vec![],
            });
        } else {
            self.groups[self.active].name = name.into()
        }
        Ok(())
    }
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from != to && from < self.tasks().len() && to < self.tasks().len() {
            let t = self.items().remove(from);
            self.items().insert(to, t);
        }
    }
    pub fn transfer(&mut self, i: usize, dest: usize) {
        if dest != self.active && dest < self.groups.len() && i < self.tasks().len() {
            let t = self.items().remove(i);
            self.groups[dest].tasks.insert(0, t);
        }
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let list: Self = serde_json::from_slice(&bytes)?;
        if list.groups.len() > 20
            || list.active >= list.groups.len()
            || list.position > 100
            || list.delay > 3000
            || list.leave > 5000
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "分组或设置超出范围",
            ));
        }
        Ok(list)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        let mut out = fs::File::create(&tmp)?;
        out.write_all(&serde_json::to_vec_pretty(self)?)?;
        out.sync_all()?;
        drop(out);
        if path.try_exists()? {
            fs::copy(path, path.with_extension("json.bak"))?;
        }
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        if unsafe {
            MoveFileExW(
                wide(&tmp).as_ptr(),
                wide(path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_tasks_stay_plain() {
        let old = r#"{"title":"https://example.org","done":false}"#;
        let task: Task = serde_json::from_str(old).unwrap();
        assert_eq!(task.link, None);
        assert_eq!(task.script, None);
        assert_eq!(serde_json::to_string(&task).unwrap(), old);
    }
    #[test]
    fn quick_links_and_edits() {
        let url = "https://example.org/资料?a=1&b=2#详情";
        let mut t = Task::from_input(&format!("项目 文档  {url} "));
        assert_eq!(t.title, "项目 文档");
        assert_eq!(t.link.as_deref(), Some(url));
        assert!(t.set_link("file:///C:/docs").is_err());
        assert_eq!(t.link.as_deref(), Some(url));
        t.set_link("http://localhost:3000").unwrap();
        assert_eq!(t.title, "项目 文档");
        let mut bare = Task::from_input(url);
        bare.set_link("https://example.com").unwrap();
        assert_eq!(bare.title, "https://example.com");
        for plain in [
            "写周报",
            "https://",
            "http:///a",
            "https://a\0b",
            "javascript:test",
            "https://a b",
            "file:///a.cmd",
        ] {
            let task = Task::from_input(plain);
            assert_eq!(task.title, plain);
            assert!(task.link.is_none());
            assert!(!web_link(plain));
        }
    }
    #[test]
    fn grouping() {
        let mut l = List::default();
        assert!(l.rename(true, " 今天 ").is_err());
        assert!(l.rename(true, "   ").is_err());
        l.rename(true, " 工作 ").unwrap();
        assert_eq!(l.active, 2);
        assert_eq!(l.groups[2].name, "工作");
        l.rename(false, "项目").unwrap();
        assert_eq!(l.groups.len(), 3);
    }
    #[test]
    fn moves_keep_status() {
        let mut l = List::default();
        for t in ["一", "二", "三"] {
            l.items().push(Task {
                title: t.into(),
                done: t == "一",
                ..Task::default()
            })
        }
        l.items()[0].script = Some(r"C:\脚本\示例.ps1".into());
        l.items()[0].set_link("https://example.com").unwrap();
        let first = l.tasks()[0].clone();
        l.reorder(0, 2);
        l.reorder(99, 0);
        assert_eq!(l.tasks()[2].title, "一");
        l.transfer(2, 1);
        assert_eq!(l.count(0), 2);
        assert_eq!(l.count(1), 0);
        assert_eq!(l.groups[1].tasks[0], first);
    }
    #[test]
    fn save_and_recover() {
        let dir = std::env::temp_dir().join(format!("deskedge-test-{}", std::process::id()));
        let p = dir.join("tasks.json");
        let mut l = List::load(&p).unwrap();
        l.save(&p).unwrap();
        l.items().push(Task {
            title: "中文 & 📝".into(),
            done: true,
            link: Some("https://example.com/文档".into()),
            script: Some(r"C:\脚本\每日 备份.cmd".into()),
        });
        l.save(&p).unwrap();
        assert_eq!(l, List::load(&p).unwrap());
        assert_eq!(
            List::default(),
            List::load(&p.with_extension("json.bak")).unwrap()
        );
        l.active = 99;
        l.save(&p).unwrap();
        assert!(List::load(&p).is_err());
        fs::write(&p, b"bad").unwrap();
        assert!(List::load(&p).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"bad");
        fs::remove_file(p.with_extension("json.bak")).unwrap();
        fs::remove_file(p).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
