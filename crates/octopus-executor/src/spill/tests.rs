use std::cell::RefCell;

use super::*;

const FREE: u64 = 1234;

fn prepare(spill_dir: &Path) -> Result<SpillSpace, SpillError> {
    SpillSpace::prepare(spill_dir, "exec-1", |_| Ok(FREE))
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().next().is_none()
}

#[test]
fn a_missing_spill_dir_is_created() {
    let root = tempfile::tempdir().unwrap();
    let spill_dir = root.path().join("not/yet");
    let space = prepare(&spill_dir).unwrap();
    assert_eq!(space.dir, spill_dir.join("exec-1"));
    assert_eq!(space.limit, FREE);
    assert!(is_empty(&space.dir));
}

#[test]
fn only_the_executors_own_leftovers_are_removed() {
    let root = tempfile::tempdir().unwrap();
    let own = root.path().join("exec-1/datafusion-abc");
    let other = root.path().join("exec-2");
    fs::create_dir_all(&own).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(own.join("leftover"), "x").unwrap();
    fs::write(other.join("in-use"), "x").unwrap();
    fs::write(root.path().join("unrelated"), "x").unwrap();

    let space = prepare(root.path()).unwrap();

    assert!(is_empty(&space.dir));
    assert!(other.join("in-use").exists());
    assert!(root.path().join("unrelated").exists());
}

#[test]
fn directories_of_others_are_listed() {
    let root = tempfile::tempdir().unwrap();
    for name in ["exec-3", "exec-1", "exec-2"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    fs::write(root.path().join("file"), "x").unwrap();
    let expected = ["exec-2", "exec-3"].map(|name| root.path().join(name));
    assert_eq!(other_directories(root.path(), "exec-1").unwrap(), expected);
}

#[cfg(unix)]
#[test]
fn a_link_is_replaced_and_its_target_kept() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("precious"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("exec-1")).unwrap();

    let space = prepare(root.path()).unwrap();

    assert!(space.dir.symlink_metadata().unwrap().is_dir());
    assert!(outside.path().join("precious").exists());
}

#[test]
fn the_space_of_spill_dir_is_measured_after_the_clean_up() {
    let root = tempfile::tempdir().unwrap();
    let own = root.path().join("exec-1");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("leftover"), "x").unwrap();
    let asked = RefCell::new(Vec::new());
    SpillSpace::prepare(root.path(), "exec-1", |path| {
        assert!(is_empty(&own), "measured before the clean-up");
        asked.borrow_mut().push(path.to_owned());
        Ok(FREE)
    })
    .unwrap();
    assert_eq!(*asked.borrow(), [root.path()]);
}

#[test]
fn a_failure_names_the_key_and_the_path() {
    let root = tempfile::tempdir().unwrap();
    let error = SpillSpace::prepare(root.path(), "exec-1", |_| Err(io::Error::other("no luck")))
        .unwrap_err()
        .to_string();
    let path = root.path().display();
    assert_eq!(
        error,
        format!(
            "configuration key `data.spill_dir`: cannot measure the free space of `{path}`: no luck"
        )
    );

    // A file where the directory should be.
    let file = root.path().join("file");
    fs::write(&file, "x").unwrap();
    let error = prepare(&file).unwrap_err().to_string();
    assert!(error.contains("`data.spill_dir`"), "{error}");
}

#[test]
fn the_free_space_of_a_real_directory_is_read() {
    let root = tempfile::tempdir().unwrap();
    assert!(free_space(root.path()).unwrap() > 0);
    assert!(free_space(&root.path().join("missing")).is_err());
}
