use embed_manifest::manifest::ExecutionLevel;
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    // LIVEPC_SKIP_RESOURCES=1 skips manifest/icon embedding (handy for `cargo check` when cross-checking on Linux)
    let skip = std::env::var_os("LIVEPC_SKIP_RESOURCES").is_some();
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() && !skip {
        // Ask Windows (UAC) for administrator rights on startup.
        embed_manifest(
            new_manifest("LIVEPC").requested_execution_level(ExecutionLevel::RequireAdministrator),
        )
        .expect("unable to embed manifest");

        // Application icon + version info shown in Explorer / taskbar / Task Manager.
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/livepc.ico");
        res.set("ProductName", "LIVEPC");
        res.set("FileDescription", "LIVEPC - PC optimizer and cleaner");
        res.set("CompanyName", "LIVEPC");
        res.set("LegalCopyright", "LIVEPC");
        res.compile().expect("unable to embed icon resource");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/livepc.ico");
}
