//! The page of the settings: its categories, what each holds, and the search
//! that finds the category of a setting.

use sgkterm_core::{
    dialog::{Dialog, Target},
    i18n::Language,
    menu::Command,
    settings::{Settings, TicketDelegation},
    settings_page::{Category, matching},
};

#[test]
fn every_setting_has_a_category_and_a_name_in_each_language() {
    for language in [Language::English, Language::French, Language::Spanish] {
        for category in Category::ALL {
            assert!(!language.text(category.text()).is_empty());
        }
    }
    assert_eq!(Category::ALL.len(), 8);
}

#[test]
fn a_search_finds_the_categories_that_have_every_word() {
    let english = Language::English;
    assert_eq!(matching(english, ""), Category::ALL.to_vec());
    // By the name of a setting.
    assert_eq!(matching(english, "history"), [Category::Terminal]);
    assert_eq!(matching(english, "LOCK vault"), [Category::Security]);
    assert_eq!(matching(english, "font"), [Category::Appearance]);
    assert_eq!(matching(english, "language"), [Category::General]);
    assert_eq!(matching(english, "realm"), [Category::Kerberos]);
    // The agents of AI, and the agent of SSH.
    assert_eq!(
        matching(english, "agent"),
        [Category::Agents, Category::Advanced]
    );
    // By the name of a category.
    assert_eq!(matching(english, "keyboard"), [Category::Keyboard]);
    // In the language of the user.
    assert_eq!(
        matching(Language::French, "historique"),
        [Category::Terminal]
    );
    assert_eq!(matching(english, "zoom"), [Category::Appearance]);
    assert!(matching(english, "zzzz").is_empty());
}

#[test]
fn the_commands_of_a_category_are_those_that_open_what_it_leads_to() {
    assert!(Category::Security.commands().contains(&Command::ShowVault));
    assert!(Category::Kerberos.commands().contains(&Command::ShowTicket));
    assert!(Category::Terminal.commands().is_empty());
}

/// What each page writes back is its own, and the rest is kept.
#[test]
fn a_page_changes_only_its_settings() {
    let language = Language::English;
    let base = Settings {
        history_lines: 777,
        lock_after: Some(9),
        ssh_agent: Some("none".into()),
        ticket_delegation: TicketDelegation::TrustedServers,
        ..Settings::default()
    };
    for category in [
        Category::General,
        Category::Terminal,
        Category::Security,
        Category::Kerberos,
        Category::Advanced,
    ] {
        let mut page = Dialog::settings_page(language, category, &base);
        assert_eq!(
            page.settings_form(&base),
            Some(base.clone()),
            "{category:?}"
        );
    }
    // Writing a number in the page of the terminal moves only that.
    let mut page = Dialog::settings_page(language, Category::Terminal, &base);
    page.focus(Target::Field(0));
    page.field_mut().unwrap().preset("42");
    let read = page.settings_form(&base).expect("a number");
    assert_eq!(read.history_lines, 42);
    assert_eq!(read.lock_after, Some(9));
    assert_eq!(read.ssh_agent.as_deref(), Some("none"));
    // A word where a number is awaited is said, and nothing is given.
    page.focus(Target::Field(0));
    page.field_mut().unwrap().preset("many");
    assert_eq!(page.settings_form(&base), None);
}
