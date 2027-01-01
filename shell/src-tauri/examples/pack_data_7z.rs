//! 把资料目录打包成加密 7z（AES-256，同时加密文件名/文件头）。
//! 用法：cargo run --release --example pack_data_7z -- <资料目录> <输出.7z> <密码>

use std::path::Path;

use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
use sevenz_rust2::{ArchiveWriter, Password};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        eprintln!("用法：pack_data_7z <资料目录> <输出.7z> <密码>");
        std::process::exit(2);
    }
    let src = Path::new(&args[1]);
    let dst = Path::new(&args[2]);
    let password = &args[3];
    if password.is_empty() {
        return Err("密码不能为空".into());
    }
    let mut w = ArchiveWriter::create(dst)?;
    w.set_content_methods(vec![
        AesEncoderOptions::new(Password::from(password.as_str())).into(),
        Lzma2Options::from_level(6).into(),
    ]);
    // 文件名、目录、大小、时间都放进加密头，没密码看不到任何条目名
    w.set_encrypt_header(true);
    w.push_source_path(src, |_| true)?;
    w.finish()?;
    eprintln!("已写入：{}", dst.display());
    Ok(())
}
