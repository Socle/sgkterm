// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A file listed in `KRB5_CONFIG`, absent or empty at first, is read again by a
//! new context once written: a configuration applies without a restart.

use std::{env, fs, process::Command};

use sgkterm_krb5::Context;

const FILE: &str = "SGKTERM_REREAD_FILE";
const REALM: &str = "EXAMPLE.TEST";

fn servers() -> Vec<String> {
    Context::new().unwrap().configured_servers(REALM)
}

fn naming(server: &str) -> String {
    format!("[realms]\n    {REALM} = {{\n        kdc = {server}\n    }}\n")
}

#[test]
fn a_new_context_reads_the_file_as_it_is_now() {
    if let Ok(file) = env::var(FILE) {
        // The child, whose environment lists the file.
        assert!(servers().is_empty(), "absent");
        fs::write(&file, "").unwrap();
        assert!(servers().is_empty(), "empty");
        fs::write(&file, naming("first.example.test")).unwrap();
        assert_eq!(servers(), ["first.example.test"]);
        // At once, within the same second.
        fs::write(&file, naming("second.example.test")).unwrap();
        assert_eq!(servers(), ["second.example.test"]);
        fs::write(&file, "").unwrap();
        assert!(servers().is_empty(), "emptied");
        return;
    }
    let folder = env::temp_dir().join(format!("sgkterm-reread-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("app.conf");
    let nothing = folder.join("computer.conf");
    fs::write(&nothing, "").unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .args(["--exact", "a_new_context_reads_the_file_as_it_is_now"])
        .env(FILE, &file)
        .env(
            "KRB5_CONFIG",
            format!("{}:{}", file.display(), nothing.display()),
        )
        .status()
        .unwrap();
    fs::remove_dir_all(&folder).unwrap();
    assert!(status.success());
}
