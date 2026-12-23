use std::fs;

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/schema");

    // So `restore` can tell a backup from a newer version...
    let mut names: Vec<String> = fs::read_dir("database/migrations")
        .expect("the migrations")
        .filter_map(|file| Some(file.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort();

    println!("cargo::rustc-env=NANOCREW_MIGRATIONS={}", names.join(","));
}
