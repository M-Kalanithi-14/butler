// Embeds the Butler icon in butler.exe. Only Windows reads .ico resources.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/butler.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icon/butler.ico")
        .compile()
        .expect("failed to embed the Butler icon in butler.exe");
}
