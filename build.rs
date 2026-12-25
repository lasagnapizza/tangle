// On Windows the icon inside the program file is drawn by the app's own code.
#[cfg(windows)]
#[allow(dead_code)]
#[path = "src/icon.rs"]
mod icon;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "src/mark.rs"]
mod mark;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // Find libcef.so next to the executable, so an installed copy needs no LD_LIBRARY_PATH.
    if target == "linux" {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    }

    #[cfg(windows)]
    if target == "windows" {
        windows_resources();
    }
}

/// What Windows keeps inside the program file itself: the icon, the name it
/// shows for the program, and the list of Windows versions it was made for.
/// This needs the Windows resource compiler, so it only runs when building
/// on Windows. The download has another tangle.exe, which packaging/windows.sh
/// gives the same.
#[cfg(windows)]
fn windows_resources() {
    for file in ["src/icon.rs", "src/mark.rs", "packaging/windows/tangle.exe.manifest"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let ico = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("tangle.ico");
    std::fs::write(&ico, icon::ico_file()).expect("write the icon");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(&ico.to_string_lossy());
    res.set_manifest_file("packaging/windows/tangle.exe.manifest");
    res.set("ProductName", "Tangle Browser");
    res.set("FileDescription", "Tangle Browser");
    res.compile().expect("compile the Windows resources");
}
