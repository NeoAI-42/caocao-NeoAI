//! 把资料目录打包成 AES-256 加密的 .zip（供分享加密资料包使用）。
//! 用法：cargo run --release --example pack_data_zip -- <资料目录> <输出.zip> <密码>

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{AesMode, CompressionMethod, ZipWriter};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let p = e.path();
        let ft = e.file_type()?;
        if ft.is_dir() {
            collect(&p, out)?;
        } else if ft.is_file() {
            out.push(p);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("用法：pack_data_zip <资料目录> <输出.zip> <密码>");
        std::process::exit(2);
    }
    let src = Path::new(&args[1]);
    let dst = Path::new(&args[2]);
    let password = &args[3];
    let mut files = Vec::new();
    collect(src, &mut files)?;
    files.sort();
    let mut zip = ZipWriter::new(File::create(dst)?);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .with_aes_encryption(AesMode::Aes256, password);
    for path in &files {
        let rel = path.strip_prefix(src)?;
        let name = rel.to_string_lossy().replace('\\', "/");
        zip.start_file(name, options)?;
        let mut f = File::open(path)?;
        io::copy(&mut f, &mut zip)?;
    }
    zip.finish()?;
    eprintln!("已写入 {} 个文件：{}", files.len(), dst.display());
    Ok(())
}
