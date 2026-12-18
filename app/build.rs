fn main() {
    println!("cargo:rerun-if-changed=assets/relay.ico");
    println!("cargo:rerun-if-changed=assets/relay_icon.png");
    println!("cargo:rerun-if-changed=ui/app.slint");

    slint_build::compile("ui/app.slint").expect("Slint compilation failed");

    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("assets/relay.ico", "1");
    res.set("ProductName", "Relay");
    res.set("FileDescription", "Relay — Auto Clicker & Macro Workbench");
    res.compile()
        .expect("failed to compile Windows icon resource");
}
