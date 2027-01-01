# 第三方组件与许可声明

本项目自有代码采用 [MIT 许可证](LICENSE)。下列第三方组件按各自许可提供，版权归各自作者所有。

## 字体

- NanumGothicCoding（`web/fonts/NanumGothicCoding-Bold.ttf`）：Copyright © NHN Corporation / Sandoll Communications，SIL Open Font License 1.1。许可全文见 `web/fonts/OFL.txt`，随 Web 前端和应用一起分发。

## Rust 依赖

构建所用 Rust crate 及版本以根目录 `Cargo.lock` 为准，主要包括：

- encoding_rs — Apache-2.0 OR MIT
- serde / serde_json — Apache-2.0 OR MIT
- png — MIT OR Apache-2.0
- flate2 / miniz_oxide / crc32fast / adler2 / fdeflate / simd-adler32 / zlib-rs 等 — MIT / Apache-2.0 / Zlib（png 的传递依赖）
- zip — MIT
- tokio — MIT
- 其余传递依赖（proc-macro2、quote、syn、unicode-ident 等）— MIT OR Apache-2.0

桌面/移动外壳依赖（`shell/src-tauri/Cargo.lock`）：

- Tauri 2、tauri-build、tauri-plugin-dialog — Apache-2.0 OR MIT，及其传递依赖（按其各自许可）
- zip、tokio、serde、serde_json（同上）

## 前端与构建工具

- Playwright / playwright-core — Apache-2.0（仅开发与测试依赖）
- @tauri-apps/cli 及相关平台包 — Apache-2.0 OR MIT（仅构建工具）
- fsevents — MIT（开发依赖）

## 运行时

- WebView2 Runtime（Windows，由 Microsoft 提供）
- 系统 WebKit（macOS / iOS）与系统 WebView（Android）

各依赖的完整版权与许可文本可在对应 crate/包的发布源中查阅；发布安装包前应按实际构建所用版本复核。