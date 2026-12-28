fn main() {
    let f = "../src/Version.cs";
    println!("cargo:rerun-if-changed={f}");
    let s = std::fs::read_to_string(f).expect("src/Version.cs");
    let v = s.split("Version = \"").nth(1).and_then(|r| r.split('"').next()).expect("no version in src/Version.cs");
    println!("cargo:rustc-env=VANTIX_VERSION={v}");
}
