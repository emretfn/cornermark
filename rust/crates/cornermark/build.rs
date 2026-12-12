//! `identity::current()` reads `CORNERMARK_RELEASE` at compile time. On Windows this also puts
//! the icon and version details into the executable (Explorer, the taskbar, Settings › Apps), as
//! Pano does, from a resource script written here so the version always equals the crate's.

fn main() {
    println!("cargo:rerun-if-env-changed=CORNERMARK_RELEASE");
    for f in ["assets/cornermark.ico", "assets/cornermark-dev.ico"] {
        println!("cargo:rerun-if-changed={f}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let release = std::env::var_os("CORNERMARK_RELEASE").is_some();
    let (name, icon) = if release { ("Cornermark", "cornermark.ico") } else { ("Cornermark Dev", "cornermark-dev.ico") };
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon = manifest.join("assets").join(icon).display().to_string().replace('\\', "\\\\");
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let mut parts: Vec<u16> = version.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let numbers = parts.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let rc = format!(
        r#"// Written by build.rs.
1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION     {numbers}
PRODUCTVERSION  {numbers}
FILEOS          0x40004
FILETYPE        0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "{name}"
      VALUE "ProductName", "{name}"
      VALUE "FileDescription", "{name}"
      VALUE "ProductVersion", "{version}"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "{name}.exe"
      VALUE "LegalCopyright", "{name}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("cornermark.rc");
    std::fs::write(&out, rc).expect("write cornermark.rc");
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().expect("compile cornermark.rc");
}
