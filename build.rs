fn main() {
    if let Err(e) = system_deps::Config::new().probe() {
        eprintln!("Error: failed to probe system dependencies.");
        eprintln!("{e}");
        eprintln!();
        eprintln!("Make sure the following libraries are installed:");
        eprintln!("  libcdio-dev, libcdio-paranoia-dev, libiso9660-dev, libudf-dev");
        std::process::exit(1);
    }
}
