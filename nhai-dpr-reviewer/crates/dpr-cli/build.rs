fn main() {
    #[cfg(all(feature = "win7", feature = "cuda"))]
    compile_error!("Features `win7` and `cuda` are mutually exclusive: CUDA builds target Windows 10/11 only.");

    #[cfg(feature = "win7")]
    {
        thunk::thunk();
        println!("cargo:rustc-link-arg=/SUBSYSTEM:CONSOLE,6.01");
    }
}
