use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub struct Task {
    pub title: String,
    pub done: bool,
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
            })
        }
        l.reorder(0, 2);
        l.reorder(99, 0);
        assert_eq!(l.tasks()[2].title, "一");
        l.transfer(2, 1);
        assert_eq!(l.count(0), 2);
        assert_eq!(l.count(1), 0);
        assert!(l.groups[1].tasks[0].done);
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
