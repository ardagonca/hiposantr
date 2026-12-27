fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icon.ico");
    resource.set("ProductName", "Hiposantr");
    resource.set("FileDescription", "Hiposantr");
    resource.set("LegalCopyright", "© 2026 Arda Gonca, MIT");
    resource.compile().expect("Windows resources");
}
