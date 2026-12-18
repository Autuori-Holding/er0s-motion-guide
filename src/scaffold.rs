//! `--new`: scaffold a film file.
#![allow(unused_imports)]

use crate::*;

pub(crate) const RESERVED: &[&str] = &[
    "mod", "self", "super", "crate", "type", "match", "move", "use", "fn", "loop", "for", "if",
    "else", "while", "as", "in", "let", "struct", "enum", "impl", "trait", "ref", "pub", "static",
    "const", "mut", "return", "true", "false", "where", "async", "await", "dyn", "box", "break",
    "continue", "extern", "unsafe",
];

/// Copy the starter into src/films/<name>.rs. build.rs registers it on the next build.
pub(crate) fn film_name_stem(name: &str) -> Result<String, String> {
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        return Err("Use a lowercase name: letters, digits, - or _, starting with a letter".into());
    }
    let stem = name.replace('-', "_");
    if RESERVED.contains(&stem.as_str()) {
        return Err(format!(
            "'{name}' is a reserved Rust word. Pick another name."
        ));
    }
    Ok(stem)
}

pub(crate) fn scaffold(name: &str) -> Result<(), String> {
    let stem = film_name_stem(name)?;
    let dir = Path::new("src/films");
    if !dir.is_dir() {
        return Err("Run --new from the project root (the folder with Cargo.toml)".into());
    }
    let file = dir.join(format!("{stem}.rs"));
    if file.exists() {
        return Err(format!("Film '{name}' already exists. Pick a new name."));
    }
    let tpl = include_str!("films/starter.rs");
    let body = tpl.split("#[cfg(test)]").next().unwrap_or(tpl);
    fs::write(&file, format!("// Film: {name}\n{body}")).map_err(|e| e.to_string())?;
    println!("Created {}", file.display());
    println!("Edit it, then run: cargo run --release -- {name} --info");
    Ok(())
}
