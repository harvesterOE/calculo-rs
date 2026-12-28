use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn localizar_rc() -> Option<PathBuf> {
    if let Ok(p) = env::var("RC")
        && Path::new(&p).is_file()
    {
        return Some(PathBuf::from(p));
    }
    if Command::new("rc.exe")
        .arg("/?")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versoes: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        versoes.sort();
        versoes.reverse();
        for v in versoes {
            let candidato = v.join("x64").join("rc.exe");
            if candidato.is_file() {
                return Some(candidato);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/calculo-rs.ico");
    println!("cargo:rerun-if-changed=assets/calculo-rs.rc");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Some(rc) = localizar_rc() else {
        println!(
            "cargo:warning=rc.exe não encontrado; executáveis serão gerados sem ícone embutido."
        );
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_file = out_dir.join("calculo-rs.res");
    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg("assets/calculo-rs.rc")
        .status();
    if let Ok(st) = status
        && st.success()
        && res_file.is_file()
    {
        println!("cargo:rustc-link-arg-bins={}", res_file.display());
    }
}
