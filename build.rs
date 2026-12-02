fn main() {
    println!("cargo:rerun-if-changed=assets/rightlang.ico");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/rightlang.ico", "1");
        res.compile()
            .expect("failed to compile Windows icon resource");
    }
}
