use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn compile_windows_resource(manifest: &Path) {
    let icon = manifest.join("assets").join("sslvpn-lite.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();

    if target_env == "msvc" {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(icon.to_str().expect("icon path must be valid UTF-8"));
        resource.set("FileDescription", "SSL VPN Lite");
        resource.set("ProductName", "SSL VPN Lite");
        resource.set("OriginalFilename", "sslvpn-lite.exe");
        resource.set("FileVersion", &version);
        resource.set("ProductVersion", &version);
        resource
            .compile()
            .expect("failed to compile the Windows icon/version resource");
        return;
    }

    if target_env == "gnu" {
        // winresource passes -I<manifest dir> to GNU windres without quoting; paths
        // containing spaces break the C preprocessor. Build the tiny resource in a
        // spaceless temp directory instead.
        let work = env::temp_dir()
            .join("sslvpn-lite-resource")
            .join(format!("{version}-{}", env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default()));
        fs::create_dir_all(&work).expect("create resource build directory");
        fs::copy(&icon, work.join("sslvpn-lite.ico")).expect("copy icon resource");
        fs::write(work.join("resource.rc"), "1 ICON \"sslvpn-lite.ico\"\n")
            .expect("write resource script");
        let architecture = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
        let bfd_target = if architecture == "x86_64" { "pe-x86-64" } else { "pe-i386" };
        let status = Command::new("windres")
            .current_dir(&work)
            .args(["--target", bfd_target, "resource.rc", "resource.o"])
            .status()
            .expect("run windres (install binutils/w64devkit and put it on PATH)");
        assert!(status.success(), "windres failed to compile the icon resource");
        println!("cargo:rustc-link-arg={}", work.join("resource.o").display());
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().expect("crate directory");
    let dist = root.join("dist");
    let target = root.join("target");
    let helper = env::var_os("SSLVPN_LITE_HELPER_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let packaged = dist.join("vpnconnect-helper.exe");
            if packaged.is_file() {
                packaged
            } else {
                target.join("release").join("vpnconnect-helper.exe")
            }
        });
    let wintun = env::var_os("SSLVPN_LITE_WINTUN_DLL")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let packaged = dist.join("wintun.dll");
            if packaged.is_file() {
                packaged
            } else {
                target.join("wintun").join("wintun.dll")
            }
        });
    for path in [&helper, &wintun] {
        println!("cargo:rerun-if-changed={}", path.display());
        if !path.is_file() {
            panic!(
                "missing embedded resource: {}\nSet SSLVPN_LITE_HELPER_BIN / SSLVPN_LITE_WINTUN_DLL or build helper + fetch wintun first (use build.ps1).",
                path.display()
            );
        }
    }
    println!("cargo:rustc-env=SSLVPN_LITE_EMBED_HELPER={}", helper.display());
    println!("cargo:rustc-env=SSLVPN_LITE_EMBED_WINTUN={}", wintun.display());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        compile_windows_resource(&manifest);
    }
}
