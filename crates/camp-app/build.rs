//! Gives the Windows executable its icon. A no-op everywhere else.
fn main() {
    println!("cargo:rerun-if-changed=../../packaging/icons/summer-camp.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../packaging/icons/summer-camp.ico");
        // GPUI embeds its own manifest; only the icon is added here.
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the app icon: {e}");
        }
    }
}
