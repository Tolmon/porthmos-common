use porthmos_blueprint::{BUILT_IN, Blueprint};

#[test]
fn every_blueprint_file_is_built_in_and_parses() {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/blueprints");
    let mut files: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut names: Vec<_> = BUILT_IN.iter().map(|text| Blueprint::parse(text).unwrap().name().to_owned()).collect();
    files.sort();
    names.sort();
    assert_eq!(names, files);
}
