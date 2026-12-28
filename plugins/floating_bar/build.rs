fn main() {
    println!("cargo:rerun-if-changed=ui/floating_bar.slint");
    println!("cargo:rerun-if-changed=../../app/ui");
    slint_build::compile("ui/floating_bar.slint").expect("floating_bar.slint failed to compile");
}
