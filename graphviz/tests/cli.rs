#[test]
fn version_flag_matches_c() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-V").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr),
               "dot - graphviz version 16.1.0\n");
}

#[test]
fn version_flag_exits_zero() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-V").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn no_arguments_prints_usage_to_stderr_and_exits_one() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("Usage: "), "stderr was: {stderr:?}");
    assert!(stderr.contains(" -V          - Print version and exit\n"));
    assert_eq!(out.status.code(), Some(1));
}
