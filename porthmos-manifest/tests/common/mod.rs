use porthmos_error::Error;
use tempfile::TempDir;

/// A project `shop` with host `web1` and one environment `dev` holding `env_file`.
pub fn repo(env_file: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let project = "format = 1\nname = \"shop\"\nhosts = [\"web1\"]\n[environments.dev]\n";
    std::fs::write(dir.path().join("project.toml"), project).unwrap();
    std::fs::create_dir(dir.path().join("env")).unwrap();
    std::fs::write(dir.path().join("env/dev.toml"), env_file).unwrap();
    dir
}

pub fn codes(errors: &[Error]) -> Vec<&str> {
    errors.iter().map(|error| error.code.as_ref()).collect()
}
