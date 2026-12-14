// Embeds the app icon and version info into the exe so Explorer and the taskbar show the logo.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "MusicXCST Downloader");
        res.set("FileDescription", "MusicXCST Downloader");
        res.set("CompanyName", "B1progame");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the exe icon: {e}");
        }
    }
}
