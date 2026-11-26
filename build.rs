// Embeds the app icon in the .exe. Never fails the build: if the resource compiler is missing it just warns.
fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("museek.ico");
        res.set("ProductName", "Museek");
        res.set("FileDescription", "Museek music overlay");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
