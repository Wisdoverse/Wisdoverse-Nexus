use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
use std::process::Command;

#[test]
fn provider_commands_require_a_usable_selected_key() {
    let agents = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/agents");
    let commands = [
        &["test-provider", "--stream"][..],
        &["agent", "run", "provider-test", "--dir", agents][..],
    ];
    let mut key_cases = vec![
        (None, false),
        (Some(OsString::new()), false),
        (Some(OsString::from(" \t\u{2003}")), false),
    ];
    #[cfg(unix)]
    key_cases.push((Some(OsString::from_vec(vec![0xff])), false));
    key_cases.push((Some(OsString::from("synthetic-selected-key")), true));

    for (provider, key_name, other_provider, other_key) in [
        ("openai", "OPENAI_API_KEY", "anthropic", "ANTHROPIC_API_KEY"),
        ("anthropic", "ANTHROPIC_API_KEY", "openai", "OPENAI_API_KEY"),
    ] {
        let expected =
            format!("error: invalid argument: set {key_name} to a nonblank UTF-8 API key");
        for args in commands {
            for (key, usable) in &key_cases {
                let mut command = Command::new(env!("CARGO_BIN_EXE_nexis-cli"));
                command
                    .env_clear()
                    .env("NEXIS_DEFAULT_PROVIDER", other_provider)
                    .env(other_key, "synthetic-other-key")
                    .env("OPENAI_API_BASE", "http://[")
                    .env("ANTHROPIC_API_BASE", "http://[")
                    .args(args)
                    .args(["--provider", provider, "--prompt", "synthetic prompt"]);
                if let Some(key) = key {
                    command.env(key_name, key);
                }

                let output = command.output().expect("run the CLI");
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert_eq!(
                    output.status.code(),
                    Some(1),
                    "{provider} {args:?}: {stderr}"
                );
                if *usable {
                    assert!(
                        stderr.starts_with("error: http transport error:"),
                        "{stderr}"
                    );
                } else {
                    assert_eq!(stderr.trim_end(), expected, "{provider} {args:?}");
                }
            }
        }
    }
}
