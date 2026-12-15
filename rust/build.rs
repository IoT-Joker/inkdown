fn main() {
    println!("cargo:rerun-if-changed=../build/icon.ico");
    println!("cargo:rerun-if-changed=inkdown.manifest");
    winresource::WindowsResource::new()
        .set_manifest_file("inkdown.manifest")
        .set_icon("../build/icon.ico")
        .set("ProductName", "Inkdown Rust")
        .set("FileDescription", "Inkdown Rust")
        .compile()
        .expect("Windows SDK resource compiler");
}
