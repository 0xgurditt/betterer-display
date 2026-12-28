use std::{fs, path::Path, process::Command};

#[test]
fn missing_existing_bundle_is_unverified() {
    // Keep the script inside the checkout for Git metadata, with an empty build directory.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sandbox = tempfile::tempdir_in(&root).unwrap();
    let script = ".agents/skills/verify-b-d/scripts/verify.sh";
    let copy = sandbox.path().join(script);
    fs::create_dir_all(copy.parent().unwrap()).unwrap();
    fs::copy(root.join(script), &copy).unwrap();

    let result = Command::new("bash").arg(copy).args(["live", "--existing"]).output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("UNVERIFIED") && stderr.contains("build.log"), "{stderr}");
}
