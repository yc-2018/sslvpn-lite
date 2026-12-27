use std::env;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dist = manifest.parent().expect("crate directory").join("dist");
    let helper = env::var_os("SSLVPN_LITE_HELPER_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| dist.join("vpnconnect-helper.exe"));
    let wintun = env::var_os("SSLVPN_LITE_WINTUN_DLL")
        .map(PathBuf::from)
        .unwrap_or_else(|| dist.join("wintun.dll"));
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
