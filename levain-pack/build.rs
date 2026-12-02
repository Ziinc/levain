//! levain-pack bundles for the platform it runs on, which is the one it was
//! built for (it ships one binary per platform): its target triple, so the
//! bundler need not ask rustc.
fn main() {
    let target = std::env::var("TARGET").expect("cargo sets TARGET");
    println!("cargo::rustc-env=LEVAIN_PACK_TARGET={target}");
}
