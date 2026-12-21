fn main() {
    #[cfg(windows)]
    {
        use sha2::{Digest, Sha256};
        println!("cargo:rerun-if-changed=assets/model_v4.ftz");
        println!("cargo:rerun-if-changed=assets/glotlid-v4.sha256");
        let mut file = std::fs::File::open("assets/model_v4.ftz")
            .expect("Missing GlotLID model; run ./packaging/prepare-glotlid.ps1 first");
        let mut hash = digest_io::IoWrapper(Sha256::new());
        std::io::copy(&mut file, &mut hash).expect("Could not read GlotLID model");
        assert_eq!(
            hex::encode(hash.0.finalize()),
            include_str!("assets/glotlid-v4.sha256").trim(),
            "GlotLID checksum mismatch; run ./packaging/prepare-glotlid.ps1"
        );
        println!("cargo:rerun-if-changed=docs/glotlid-LICENSE.txt");
        println!("cargo:rerun-if-changed=docs/fasttext-LICENSE.txt");
        println!("cargo:rerun-if-changed=docs/gpui-component-LICENSE.txt");
        println!("cargo:rerun-if-changed=docs/ui-NOTICES.txt");
        println!("cargo:rerun-if-changed=assets/app.rc");
        println!("cargo:rerun-if-changed=assets/nextai.ico");
        embed_resource::compile("assets/app.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Could not embed application resources");
    }
}
