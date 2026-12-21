use super::*;

#[test]
fn reloading_the_same_directory_yields_the_same_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let (id1, is_new1) = load_or_generate_identity(dir.path(), "test-controller").unwrap();
    let (id2, is_new2) = load_or_generate_identity(dir.path(), "test-controller").unwrap();
    assert!(matches!(is_new1, IsNew::YES));
    assert!(matches!(is_new2, IsNew::NO));
    assert_eq!(id1.fingerprint, id2.fingerprint);
}

#[test]
fn different_directories_get_different_identities() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let (id1, is_new1) = load_or_generate_identity(dir_a.path(), "test-controller").unwrap();
    let (id2, is_new2) = load_or_generate_identity(dir_b.path(), "test-controller").unwrap();
    assert!(matches!(is_new1, IsNew::YES));
    assert!(matches!(is_new2, IsNew::YES));
    assert_ne!(id1.fingerprint, id2.fingerprint);
}
