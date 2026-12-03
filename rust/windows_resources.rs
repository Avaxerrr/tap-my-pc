// Shared desktop metadata. Directory.Build.props remains the Windows release authority.
fn main() {
    use std::{env, fs, path::PathBuf};
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../..");
    let props_path = root.join("Directory.Build.props");
    let props = fs::read_to_string(&props_path).expect("Windows version properties unavailable");
    let field = |name: &str| {
        props
            .split(&format!("<{name}>"))
            .nth(1)
            .and_then(|s| s.split('<').next())
            .expect("Missing Windows version property")
            .trim()
            .to_owned()
    };
    let version = field("Version");
    let build: u16 = field("BuildNumber")
        .parse()
        .expect("Invalid Windows build number");
    assert_eq!(
        env::var("CARGO_PKG_VERSION").unwrap(),
        version,
        "Rust workspace version must match Directory.Build.props"
    );
    println!("cargo:rustc-env=TAPMYPC_PRODUCT_VERSION={version}+{build}");
    println!("cargo:rerun-if-changed={}", props_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        root.join("rust/windows_resources.rs").display()
    );
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let parts: Vec<u16> = version
        .split('.')
        .map(|s| s.parse().expect("Invalid release version"))
        .collect();
    assert_eq!(parts.len(), 3);
    let host = env::var("CARGO_PKG_NAME").unwrap() == "tapmypc-host";
    let name = if host {
        "TapMyPC.exe"
    } else {
        "tapmypc-desktop.exe"
    };
    let description = if host {
        "TapMyPC background host"
    } else {
        "TapMyPC settings"
    };
    let icon = root
        .join("assets/desktop/TapMyPC.ico")
        .canonicalize()
        .unwrap();
    let manifest = root
        .join("rust/assets/app.manifest")
        .canonicalize()
        .unwrap();
    for path in [&icon, &manifest] {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let rc = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("tapmypc.rc");
    let path = |p: &std::path::Path| {
        p.to_str()
            .expect("Resource path must be Unicode")
            .trim_start_matches(r"\\?\")
            .replace('\\', "/")
    };
    fs::write(
        &rc,
        format!(
            r#"
#include <windows.h>
1 ICON "{}"
1 RT_MANIFEST "{}"
1 VERSIONINFO
FILEVERSION {},{},{},{}
PRODUCTVERSION {},{},{},{}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "TapMyPC\0"
   VALUE "FileDescription", "{}\0"
   VALUE "FileVersion", "{}.{}\0"
   VALUE "InternalName", "{}\0"
   VALUE "OriginalFilename", "{}\0"
   VALUE "ProductName", "TapMyPC\0"
   VALUE "ProductVersion", "{}+{}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#,
            path(&icon),
            path(&manifest),
            parts[0],
            parts[1],
            parts[2],
            build,
            parts[0],
            parts[1],
            parts[2],
            build,
            description,
            version,
            build,
            name,
            name,
            version,
            build
        ),
    )
    .unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
