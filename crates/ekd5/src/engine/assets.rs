//! 资源提供者。原作通过线程读取资源并等待其完成 — 采用相同方式，
//! 尚未准备好的资源返回 `Pending`，请求的命令在下一帧重试。

use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone)]
pub enum Asset {
    Ready(Rc<Vec<u8>>),
    Pending,
    Missing,
}

pub trait Assets {
    /// 文件名（大小写无关，例："LOGO.E5", "S_00.EEX"）
    fn get(&mut self, name: &str) -> Asset;
}

/// 基于内存/磁盘（原生，测试用）
pub struct DirAssets {
    pub root: std::path::PathBuf,
    cache: HashMap<String, Option<Rc<Vec<u8>>>>,
}

impl DirAssets {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into(), cache: HashMap::new() }
    }
}

impl Assets for DirAssets {
    fn get(&mut self, name: &str) -> Asset {
        let key = name.to_ascii_uppercase();
        let root = self.root.clone();
        let e = self.cache.entry(key.clone()).or_insert_with(|| {
            std::fs::read(root.join(name)).or_else(|_| std::fs::read(root.join(&key))).ok().map(Rc::new)
        });
        match e {
            Some(d) => Asset::Ready(d.clone()),
            None => Asset::Missing,
        }
    }
}
