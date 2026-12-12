fn main() {
    println!("cargo:rerun-if-changed=poo.rc");
    println!("cargo:rerun-if-changed=assets/poo.ico");
    embed_resource::compile("poo.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Windows icon resource compilation failed");
}
