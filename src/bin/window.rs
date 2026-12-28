#![windows_subsystem = "windows"]
fn main() {
    std::process::exit(vantix::ui::main(std::env::args().skip(1).collect()));
}
