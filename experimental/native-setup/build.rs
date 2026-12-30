use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets");
    let mut code=String::new();
    for name in ["greet","setup","progress","finish","farewell"] {
        let folder=PathBuf::from("assets/frames").join(name);
        let mut paths:Vec<_>=fs::read_dir(&folder).unwrap_or_else(|_|panic!("Missing frames for {name}; run prepare_assets")).map(|x|x.unwrap().path()).filter(|x|x.extension().is_some_and(|e|e=="jpg")).collect();
        paths.sort();
        assert!(!paths.is_empty(), "No frames for {name}");
        code.push_str(&format!("pub static {}: &[&[u8]] = &[\n",name.to_uppercase()));
        for p in paths {
            let p=p.canonicalize().unwrap();
            code.push_str(&format!("include_bytes!({:?}),\n",p.to_str().unwrap()));
        }
        code.push_str("];\n");
    }
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("frames.rs"),code).unwrap();
}
