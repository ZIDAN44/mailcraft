//! Windows only: the DLL's version info, and on 32-bit Windows the names its functions are
//! exported under. There a `system` function's own name is decorated (`_MAPISendMail@20`), and
//! Windows looks for the plain one.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=MAILCRAFT_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86") {
        for name in ["MAPISendMail", "MAPISendMailW"] {
            println!("cargo:rustc-cdylib-link-arg=/EXPORT:{name}=_{name}@20");
        }
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "MailCraft")
        .set("FileDescription", "MailCraft: sending from other programs")
        .set("CompanyName", "Zinadin Zidan")
        .set("LegalCopyright", "Copyright (c) the MailCraft authors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "mailcraft_mapi.dll")
        .set("InternalName", "mailcraft_mapi");
    if let Err(e) = res.compile() {
        if std::env::var_os("MAILCRAFT_REQUIRE_WINRES").is_some() {
            eprintln!("embedding Windows resources failed: {e}");
            std::process::exit(1);
        }
        println!("cargo:warning=mailcraft_mapi.dll built without version resources: {e}");
    }
}
