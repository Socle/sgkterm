// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Snippets: their file, their variables, and what sending one does.

use std::fs;

use sgkterm_core::{
    dialog::{Dialog, Role, Target},
    highlight::Token,
    i18n::{Language, Text},
    input::{Key, KeyPress, Modifiers},
    inventory::LoadError,
    snippet_list::{SnippetAction, SnippetEntry, SnippetList},
    snippets::{
        NewSnippet, Sending, SnippetError, Snippets, Variable, asks_first, fill, sent, variables,
    },
    sync::Typed,
};

fn snippet(name: &str, folder: &str, tags: &[&str], text: &str) -> NewSnippet {
    NewSnippet {
        name: name.to_owned(),
        folder: folder.to_owned(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        text: text.to_owned(),
    }
}

fn variable(name: &str, default: Option<&str>, secret: bool) -> Variable {
    Variable {
        name: name.to_owned(),
        default: default.map(str::to_owned),
        secret,
    }
}

#[test]
fn variables_are_read_in_the_order_they_first_appear() {
    let text = "ssh {{host}} -p {{port:22}}\n{{ host }} {{mot-de_passe2|secret}} {{port:23}}";
    assert_eq!(
        variables(text),
        [
            variable("host", None, false),
            variable("port", Some("22"), false),
            variable("mot-de_passe2", None, true),
        ]
    );
    // Marked secret once, secret everywhere.
    assert_eq!(
        variables("{{token}} {{token|secret}}"),
        [variable("token", None, true)]
    );
    assert_eq!(
        variables("{{path:/var/log: a}}"),
        [variable("path", Some("/var/log: a"), false)]
    );
    assert_eq!(
        variables("{{empty:}}"),
        [variable("empty", Some(""), false)]
    );
}

#[test]
fn braces_that_name_no_variable_stay_as_written() {
    for text in [
        "docker ps --format '{{.Names}}'",
        "{{ .Status }} {{json .}} {{range $x := .}}",
        "{{}} {{ }} {{1st}} {{a b}} {{-x}}",
        "{{open\n}} {{a:b\nc}} {{unfinished",
        "{{x|other}} {{x|secret:1}}",
        "awk '{{print $1}}'",
        "\\{{kept}}",
    ] {
        assert!(variables(text).is_empty(), "{text}");
    }
    // A backslash writes braces that would otherwise be read.
    assert_eq!(fill("\\{{end}} {{end}}", &[("end", "x")]), "{{end}} x");
    assert_eq!(fill("{{.Names}} {{a", &[]), "{{.Names}} {{a");
}

#[test]
fn values_are_inserted_as_they_are_typed() {
    let text = "echo {{what}} {{what}} {{n:1}} {{other}}";
    let filled = fill(text, &[("what", "$(date); {{n}}"), ("n", "")]);
    // What a value holds is not read again, and none is protected for a shell.
    assert_eq!(filled, "echo $(date); {{n}} $(date); {{n}}  ");
}

#[test]
fn inserting_adds_no_return_and_executing_adds_one() {
    let enter = Typed::Key(KeyPress {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    });
    let paste = |text: &str| Typed::Paste(text.to_owned());
    assert_eq!(sent("ls", Sending::Insert), [paste("ls")]);
    assert_eq!(sent("ls\n\n", Sending::Insert), [paste("ls")]);
    assert_eq!(sent("ls", Sending::Execute), [paste("ls"), enter.clone()]);
    assert_eq!(sent("a\nb\n", Sending::Execute), [paste("a\nb"), enter]);
    assert!(sent("\n", Sending::Insert).is_empty());
}

#[test]
fn what_would_run_by_itself_or_reach_several_panes_asks_first() {
    use sgkterm_core::snippets::Warning;
    let ask = |text, sending, panes: &[bool]| asks_first(text, sending, panes);
    let one = |bracketed| [bracketed];
    // Alone: only lines inserted where each break would run them.
    assert_eq!(
        ask("a\nb", Sending::Insert, &one(false)),
        Some(Warning::WouldRun)
    );
    assert_eq!(ask("a\nb", Sending::Insert, &one(true)), None);
    assert_eq!(ask("a", Sending::Insert, &one(false)), None);
    // A last break is taken off what is inserted.
    assert_eq!(ask("a\n", Sending::Insert, &one(false)), None);
    assert_eq!(ask("a\nb", Sending::Execute, &one(false)), None);
}

#[test]
fn synchronized_panes_confirm_any_line_break_even_the_return_added() {
    use sgkterm_core::snippets::{Warning, asks_first_together};
    let ask = asks_first_together;
    assert_eq!(ask("ls", Sending::Insert, &[false, false]), None);
    assert_eq!(
        ask("ls\n", Sending::Insert, &[true, true]),
        Some(Warning::SeveralPanes)
    );
    assert_eq!(
        ask("ls", Sending::Execute, &[true, true]),
        Some(Warning::SeveralPanes)
    );
    assert_eq!(
        ask("a\nb", Sending::Insert, &[true, true]),
        Some(Warning::SeveralPanes)
    );
    assert_eq!(
        ask("a\nb", Sending::Insert, &[true, false]),
        Some(Warning::WouldRun)
    );
}

#[test]
fn snippets_are_written_and_read_back() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("snippets.toml");
    assert!(Snippets::load(&file).unwrap().all().is_empty());
    let mut snippets = Snippets::default();
    snippets
        .add(snippet(
            " Uptime ",
            " linux / base ",
            &["b", "a", "A"],
            "uptime\r\n",
        ))
        .unwrap();
    snippets
        .add(snippet("disk", "", &[], "df -h\n\tdu"))
        .unwrap();
    snippets.save(&file).unwrap();
    let read = Snippets::load(&file).unwrap();
    assert_eq!(read, snippets);
    // By folder, then by name.
    let listed: Vec<(&str, &str)> = read
        .all()
        .iter()
        .map(|one| (one.folder.as_str(), one.name.as_str()))
        .collect();
    assert_eq!(listed, [("", "disk"), ("linux/base", "Uptime")]);
    assert_eq!(read.all()[1].tags, ["a", "b"]);
    assert_eq!(read.all()[1].text, "uptime\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_snippet_that_cannot_be_kept_is_refused() {
    let mut snippets = Snippets::default();
    snippets.add(snippet("a", "f", &[], "x")).unwrap();
    let refused = |new| snippets.clone().add(new).unwrap_err();
    assert_eq!(refused(snippet(" ", "", &[], "x")), SnippetError::BadName);
    assert_eq!(
        refused(snippet("a\u{7}", "", &[], "x")),
        SnippetError::BadName
    );
    assert_eq!(
        refused(snippet("A", "F", &[], "x")),
        SnippetError::NameTaken
    );
    assert_eq!(
        refused(snippet("b", "x//y", &[], "x")),
        SnippetError::BadFolder
    );
    assert_eq!(
        refused(snippet("b", "", &["a,b"], "x")),
        SnippetError::BadTag
    );
    assert_eq!(refused(snippet("b", "", &[], " \n ")), SnippetError::NoText);
    for text in ["a\u{1b}b", "a\u{0}", "a\u{202e}b"] {
        assert_eq!(refused(snippet("b", "", &[], text)), SnippetError::BadText);
    }
    let long = "x".repeat(65 * 1024);
    assert_eq!(refused(snippet("b", "", &[], &long)), SnippetError::BadText);
    // The same name in another folder is another snippet.
    assert!(snippets.add(snippet("a", "g", &[], "x")).is_ok());
}

#[test]
fn a_snippet_is_changed_and_removed() {
    let mut snippets = Snippets::default();
    let first = snippets.add(snippet("a", "", &[], "x")).unwrap();
    let second = snippets.add(snippet("b", "", &[], "y")).unwrap();
    assert_ne!(first, second);
    snippets
        .update(first, snippet("a", "", &["t"], "z"))
        .unwrap();
    assert_eq!(snippets.get(first).unwrap().text, "z");
    assert_eq!(
        snippets.update(first, snippet("b", "", &[], "z")),
        Err(SnippetError::NameTaken)
    );
    assert_eq!(snippets.remove(second).unwrap().name, "b");
    assert_eq!(snippets.remove(second), None);
    assert_eq!(
        snippets.update(second, snippet("b", "", &[], "z")),
        Err(SnippetError::Gone)
    );
}

#[test]
fn a_damaged_or_newer_file_is_not_taken_for_an_empty_one() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("snippets.toml");
    let one = "[[snippet]]\nid = 1\nname = \"a\"\ntext = \"x\"\n";
    for damaged in [
        "[".to_owned(),
        one.to_owned(),
        format!("version = 1\n{one}{one}"),
        format!("version = 1\nsurprise = 1\n{one}"),
        "version = 1\n[[snippet]]\nid = 1\nname = \"a\"\ntext = \"\\u001b\"\n".to_owned(),
    ] {
        fs::write(&file, &damaged).unwrap();
        assert!(
            matches!(Snippets::load(&file), Err(LoadError::Damaged(_))),
            "{damaged}"
        );
    }
    fs::write(&file, "version = 2\nx = 1\n").unwrap();
    assert_eq!(Snippets::load(&file), Err(LoadError::Newer));
    // Written by hand, without the next identifier.
    fs::write(&file, format!("version = 1\n{one}")).unwrap();
    let mut read = Snippets::load(&file).unwrap();
    assert_eq!(read.add(snippet("b", "", &[], "y")).unwrap(), 2);
}

fn some() -> Snippets {
    let mut snippets = Snippets::default();
    for new in [
        snippet(
            "restart",
            "services/web",
            &["web"],
            "systemctl restart nginx",
        ),
        snippet(
            "status",
            "services",
            &["check"],
            "systemctl status {{unit}}",
        ),
        snippet("disk", "", &["check", "web"], "df -h"),
    ] {
        snippets.add(new).unwrap();
    }
    snippets
}

/// The snippets listed, each after its folder.
fn titles(list: &SnippetList) -> Vec<String> {
    list.entries(Language::English)
        .into_iter()
        .map(|entry| match entry.folder.as_str() {
            "" => entry.name,
            folder => format!("{folder}/{}", entry.name),
        })
        .collect()
}

fn search(list: &mut SnippetList, text: &str) {
    list.search.select_all();
    list.search.backspace();
    list.search.insert(text);
    list.searched();
}

#[test]
fn the_list_is_searched_by_words_folders_and_tags() {
    let mut list = SnippetList::new(some());
    assert_eq!(
        titles(&list),
        ["disk", "services/status", "services/web/restart"]
    );
    for (typed, found) in [
        ("SYSTEMCTL", vec!["services/status", "services/web/restart"]),
        ("web restart", vec!["services/web/restart"]),
        ("tag:web", vec!["disk", "services/web/restart"]),
        ("tag:we", vec![]),
        (
            "folder:services",
            vec!["services/status", "services/web/restart"],
        ),
        ("folder:services/web", vec!["services/web/restart"]),
        ("folder:serv", vec![]),
        ("tag:check status", vec!["services/status"]),
        ("nothing", vec![]),
    ] {
        search(&mut list, typed);
        assert_eq!(titles(&list), found, "{typed}");
    }
    assert_eq!(list.chosen(), None);
}

#[test]
fn the_list_keeps_a_choice_and_asks_before_removing() {
    let mut list = SnippetList::new(some());
    assert_eq!(list.chosen().unwrap().name, "disk");
    list.next();
    list.next();
    list.next();
    assert_eq!(list.chosen().unwrap().name, "disk");
    list.previous();
    assert_eq!(list.chosen().unwrap().name, "restart");
    assert_eq!(list.request_removal(), None);
    assert!(list.armed());
    list.previous();
    assert!(!list.armed());
    assert_eq!(list.request_removal(), None);
    let chosen = list.chosen().unwrap().id;
    assert_eq!(list.request_removal(), Some(chosen));
    // Shown anew, the list stays on what it can.
    let mut kept = some();
    kept.remove(chosen);
    list.show(kept);
    assert_eq!(titles(&list), ["disk", "services/web/restart"]);
    assert!(list.chosen().is_some());
    list.choose(1);
    assert_eq!(list.selected(), Some(1));
}

#[test]
fn variables_are_asked_with_the_text_that_will_be_sent() {
    let text = "login {{user:root}} {{password|secret}}\n{{note}}";
    for language in Language::ALL {
        let mut form = Dialog::snippet_variables(language, "sign in", text, Sending::Execute);
        let labels: Vec<&str> = form.fields.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["user", "password", "note"], "{language:?}");
        assert_eq!(form.fields[0].input.text(), "root");
        assert!(form.fields[1].input.masked && !form.fields[0].input.masked);
        assert_eq!(form.preview.as_deref(), Some("login root \n"));
        form.focus(Target::Field(1));
        form.field_mut().unwrap().insert("s3cret");
        form.edited();
        // A secret is never shown.
        assert_eq!(form.preview.as_deref(), Some("login root ••••••\n"));
        assert_eq!(form.snippet_text(), "login root s3cret\n");
        form.focus(Target::Field(2));
        assert_eq!(form.submit(), Some(Role::Accept), "{language:?}");
    }
}

#[test]
fn a_click_under_the_text_of_a_form_writes_at_its_end() {
    let snippets = Snippets::default();
    let mut form = Dialog::snippet_form(Language::English, None, &snippets);
    // The field says what it holds, as the others do.
    assert_eq!(form.area_label.as_deref(), Some("Command"));
    // From the name, where the keyboard starts, into the empty field.
    assert_ne!(form.target(), Target::Area);
    form.click_below_text();
    assert_eq!(form.target(), Target::Area);
    form.area_mut().unwrap().insert("uptime\ndf -h");
    form.area_mut().unwrap().click(0, 2, false);
    form.focus(Target::Field(0));
    form.click_below_text();
    form.area_mut().unwrap().insert(" /");
    assert_eq!(form.area.as_ref().unwrap().text(), "uptime\ndf -h /");
}

#[test]
fn a_snippet_is_written_in_a_form_of_several_lines() {
    let mut snippets = some();
    let mut form = Dialog::snippet_form(Language::English, None, &snippets);
    form.field_mut().unwrap().insert("uptime");
    form.focus(Target::Area);
    form.area_mut().unwrap().insert("uptime");
    // Return writes a line; it saves nothing.
    assert_eq!(form.submit(), None);
    form.area_mut().unwrap().insert("who");
    form.focus(Target::Button(0));
    assert_eq!(form.submit(), Some(Role::Accept));
    assert!(
        form.save_snippet(Language::English, &mut snippets),
        "{:?}",
        form.error
    );
    let added = snippets.all().iter().find(|s| s.name == "uptime").unwrap();
    assert_eq!(added.text, "uptime\nwho");

    let id = added.id;
    let mut form = Dialog::snippet_form(Language::English, Some(id), &snippets);
    assert_eq!(form.fields[0].input.text(), "uptime");
    assert_eq!(form.area.as_ref().unwrap().text(), "uptime\nwho");
    form.field_mut().unwrap().select_all();
    form.field_mut().unwrap().insert("disk");
    assert!(!form.save_snippet(Language::English, &mut snippets));
    assert!(form.error.is_some());
}

fn entry<'a>(entries: &'a [SnippetEntry], name: &str) -> &'a SnippetEntry {
    entries
        .iter()
        .find(|entry| entry.name == name)
        .expect("the snippet is listed")
}

/// The lines shown of an entry.
fn shown(entry: &SnippetEntry) -> Vec<String> {
    entry
        .lines
        .iter()
        .map(|line| line.iter().map(|span| span.text.as_str()).collect())
        .collect()
}

#[test]
fn each_entry_of_the_panel_has_its_folder_its_command_and_its_buttons() {
    let mut snippets = some();
    snippets
        .add(snippet("long", "", &[], "one\ntwo\n\tthree\nfour\nfive"))
        .unwrap();
    let mut list = SnippetList::new(snippets);
    for language in Language::ALL {
        let entries = list.entries(language);
        assert_eq!(entries.len(), 4);
        let restart = entry(&entries, "restart");
        assert_eq!(restart.folder, "services/web");
        assert_eq!(restart.tags, ["web"]);
        assert_eq!(shown(restart), ["systemctl restart nginx"]);
        assert_eq!(restart.lines[0][0].token, Token::Command);
        assert_eq!(restart.more, None);
        let actions: Vec<_> = restart.buttons.iter().map(|button| button.action).collect();
        assert_eq!(
            actions,
            [
                SnippetAction::Execute,
                SnippetAction::Insert,
                SnippetAction::Copy,
                SnippetAction::Edit,
                SnippetAction::Remove
            ]
        );
        assert!(
            restart
                .buttons
                .iter()
                .all(|button| !button.tooltip.is_empty())
        );
    }
    // A long one shows its first lines, and all of them once chosen.
    let entries = list.entries(Language::English);
    let long = entry(&entries, "long");
    assert!(!long.chosen);
    assert_eq!(shown(long), ["one", "two", "    three"]);
    assert_eq!(long.more.as_deref(), Some("2 more lines"));
    list.choose_id(long.id);
    let entries = list.entries(Language::English);
    let long = entry(&entries, "long");
    assert!(long.chosen);
    assert_eq!(shown(long).len(), 5);
    assert_eq!(long.more, None);
}

#[test]
fn an_entry_is_removed_by_its_own_button_pressed_twice() {
    let mut list = SnippetList::new(some());
    let id = entry(&list.entries(Language::English), "restart").id;
    let remove = |list: &SnippetList, name| {
        let entries = list.entries(Language::English);
        let button = entry(&entries, name)
            .buttons
            .iter()
            .find(|button| button.action == SnippetAction::Remove)
            .unwrap()
            .clone();
        (button.armed, button.tooltip)
    };
    assert!(!remove(&list, "restart").0);
    assert_eq!(list.request_removal_of(id), None);
    let confirm = Language::English.text(Text::ConfirmRemove).to_owned();
    assert_eq!(remove(&list, "restart"), (true, confirm));
    assert!(!remove(&list, "disk").0);
    assert_eq!(list.request_removal_of(id), Some(id));
    // The button of another one only arms its own.
    list.request_removal_of(id);
    let other = entry(&list.entries(Language::English), "disk").id;
    assert_eq!(list.request_removal_of(other), None);
    assert!(remove(&list, "disk").0 && !remove(&list, "restart").0);
    assert_eq!(list.request_removal_of(999), None);
}

#[test]
fn what_is_copied_is_the_command_as_it_would_be_sent_or_written() {
    let mut snippets = some();
    let braces = snippets
        .add(snippet("braces", "", &[], "echo \\{{x}}"))
        .unwrap();
    let list = SnippetList::new(snippets);
    let entries = list.entries(Language::English);
    assert_eq!(
        list.text_to_copy(entry(&entries, "restart").id).as_deref(),
        Some("systemctl restart nginx")
    );
    // With variables to ask for, it is copied as written.
    assert_eq!(
        list.text_to_copy(entry(&entries, "status").id).as_deref(),
        Some("systemctl status {{unit}}")
    );
    assert_eq!(list.text_to_copy(braces).as_deref(), Some("echo {{x}}"));
    assert_eq!(list.text_to_copy(999), None);
}
