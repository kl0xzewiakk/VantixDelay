fn main() {
    std::process::exit(vantix::cli::run(std::env::args().skip(1).collect()));
}
