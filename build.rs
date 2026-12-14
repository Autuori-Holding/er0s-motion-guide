use std::{env, fs, path::PathBuf};

// Registers every src/films/<name>.rs automatically, so `--new` only has to write one file.
// File `my_film.rs` becomes the film "my-film" and must expose `pub fn film() -> Film`.
fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("src")
        .join("films");
    println!("cargo:rerun-if-changed=src/films");
    let mut names = vec![];
    for e in fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            let ident = stem.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if stem != "mod" && ident {
                names.push(stem);
            }
        }
    }
    names.sort();
    let mut s = String::new();
    for n in &names {
        s += &format!(
            "#[path = {:?}]\npub mod {};\n",
            dir.join(format!("{n}.rs")).to_string_lossy(),
            n
        );
    }
    s += "pub fn all() -> Vec<(&'static str, crate::film::Film)> {\n    vec![\n";
    for n in &names {
        s += &format!("        ({:?}, {}::film()),\n", n.replace('_', "-"), n);
    }
    s += "    ]\n}\n";
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("films_registry.rs"),
        s,
    )
    .unwrap();
}
