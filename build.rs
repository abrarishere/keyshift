//! Embeds the icons: 1 is the exe and "layer on" icon, 2 is the "off" tray icon.

fn main() {
    println!("cargo:rerun-if-changed=assets");
    winresource::WindowsResource::new()
        .set_icon_with_id("assets/on.ico", "1")
        .set_icon_with_id("assets/off.ico", "2")
        .compile()
        .expect("cannot embed the icons");
}
