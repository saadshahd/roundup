#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() {
    sim::stand_in::main()
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {}
