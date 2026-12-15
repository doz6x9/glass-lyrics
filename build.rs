// Gives the .exe its icon and version details. Needs rc.exe, so only with the MSVC tools.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Glass Lyrics")
            .set("FileDescription", "Glass Lyrics")
            .compile()
            .expect("embedding the icon failed");
    }
}
