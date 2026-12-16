//! Embed the application icon into Windows executables.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.png");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Chess Position Analyzer");
        res.set("FileDescription", "Chess Position Analyzer");
        res.set("LegalCopyright", "GPL-3.0-or-later");
        if let Err(error) = res.compile() {
            // Do not fail the build on machines without a resource compiler;
            // the window icon is still set at runtime.
            println!("cargo:warning=could not embed the Windows icon: {error}");
        }
    }
}
