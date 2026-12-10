//! Embeds Horizon's icon (`packaging/icons/launcher.ico`) in the Windows executables, as icon
//! resource 1: Explorer and the task bar show it, and the window takes it as its icon.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // Resolve imports before main from System32, never a nearby injector DLL (#13108).
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        // Unoptimised builds overflow Windows' default 1 MiB main-thread stack while the window
        // builds its first frame (0xC00000FD at start); release builds keep the default.
        if std::env::var("PROFILE").as_deref() == Ok("debug") {
            println!("cargo:rustc-link-arg-bins=/STACK:16777216");
        }
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let ico = format!("{dir}/../packaging/icons/launcher.ico");
    println!("cargo:rerun-if-changed={ico}");
    #[cfg(not(windows))]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let script = out.join("launcher-icon.rc");
        let resource = out.join("launcher-icon.o");
        std::fs::write(&script, format!("1 ICON {:?}\n", ico)).unwrap();
        let target = std::env::var("TARGET").unwrap();
        let arch = target.split('-').next().unwrap();
        println!("cargo:rerun-if-env-changed=WINDRES");
        let windres =
            std::env::var("WINDRES").unwrap_or_else(|_| format!("{arch}-w64-mingw32-windres"));
        let status = std::process::Command::new(windres)
            .args(["-O", "coff", "-i"])
            .arg(&script)
            .arg("-o")
            .arg(&resource)
            .status()
            .expect("running the Windows resource compiler");
        assert!(status.success(), "embedding the launcher icon");
        println!(
            "cargo:rustc-link-arg-bin=horizon-launcher={}",
            resource.display()
        );
    }
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(&ico);
        if let Err(e) = resource.compile() {
            panic!("embedding {ico}: {e}");
        }
    }
}
