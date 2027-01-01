fn main() {
    println!("cargo:rerun-if-env-changed=EKD5_SMOKE_BUILD");
    tauri_build::build()
}
