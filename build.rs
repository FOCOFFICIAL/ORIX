fn main() {
    println!("cargo:rerun-if-changed=assets/orix.ico");
    println!("cargo:rerun-if-changed=orix.rc");
    embed_resource::compile("orix.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
