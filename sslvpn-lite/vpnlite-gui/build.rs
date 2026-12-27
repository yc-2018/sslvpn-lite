use std::env;
use std::path::PathBuf;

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
}
