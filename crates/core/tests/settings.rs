use sig_comm_core::host::Account;
use sig_comm_core::name::Name;
use sig_comm_core::settings::{DeclaredApp, DeclaredSettings, Problem, Settings, SettingsProblem};

fn ordinary(_user_id: u32) -> Account {
    Account::Ordinary
}

fn app(name: &str, user_id: i64, chats: &[&str]) -> DeclaredApp {
    DeclaredApp {
        name: name.to_owned(),
        user_id: Some(user_id),
        chats: chats.iter().map(|chat| (*chat).to_owned()).collect(),
        receive_own_messages: None,
    }
}

fn with_apps(apps: Vec<DeclaredApp>) -> DeclaredSettings {
    DeclaredSettings {
        apps,
        ..DeclaredSettings::default()
    }
}

fn refusal(declared: &DeclaredSettings) -> SettingsProblem {
    Settings::check(declared, ordinary).expect_err("refused")
}

#[test]
fn applies_the_defaults_when_nothing_is_declared() {
    let settings = Settings::check(&DeclaredSettings::default(), ordinary).expect("valid");
    assert_eq!(settings.data_budget_bytes(), 50_000_000);
    assert_eq!(settings.sender_messages_per_minute(), 20);
    assert_eq!(settings.status_max_connections(), 4);
    assert_eq!(settings.apps(), []);
}

#[test]
fn accepts_each_number_only_within_its_range() {
    type Field = fn(&mut DeclaredSettings) -> &mut Option<i64>;
    let fields: [(&str, Field, &[i64], &[i64]); 3] = [
        (
            "data_budget_mb",
            |d| &mut d.data_budget_mb,
            &[1, 50, 100_000],
            &[0, -1, i64::MAX],
        ),
        (
            "sender_messages_per_minute",
            |d| &mut d.sender_messages_per_minute,
            &[1, 1_000],
            &[0, 1_001, -1],
        ),
        (
            "status_max_connections",
            |d| &mut d.status_max_connections,
            &[1, 16],
            &[0, 17],
        ),
    ];
    for (setting, field, accepted, refused) in fields {
        for &value in accepted {
            let mut declared = DeclaredSettings::default();
            *field(&mut declared) = Some(value);
            assert!(
                Settings::check(&declared, ordinary).is_ok(),
                "{setting} = {value}"
            );
        }
        for &value in refused {
            let mut declared = DeclaredSettings::default();
            *field(&mut declared) = Some(value);
            let problem = refusal(&declared);
            assert_eq!(
                (problem.setting.as_str(), problem.problem),
                (setting, Problem::OutOfRange)
            );
        }
    }
}

#[test]
fn keeps_the_declared_apps() {
    let declared = with_apps(vec![
        app("agent", 502, &["alex"]),
        app("terminal", 503, &["sam"]),
    ]);
    let settings = Settings::check(&declared, ordinary).expect("valid");
    let [agent, terminal] = settings.apps() else {
        panic!("two apps");
    };
    assert_eq!((agent.name().as_str(), agent.user_id()), ("agent", 502));
    assert_eq!(terminal.chats()[0].as_str(), "sam");
}

#[test]
fn gives_each_app_the_owners_texts_unless_it_is_told_otherwise() {
    let mut declared = with_apps(vec![
        app("agent", 502, &["alex"]),
        app("terminal", 503, &["alex"]),
        app("notes", 504, &[]),
    ]);
    declared.apps[0].receive_own_messages = Some(false);
    declared.apps[2].receive_own_messages = Some(true);
    let settings = Settings::check(&declared, ordinary).expect("valid");

    let gives = |name: &str| settings.gives_own_messages(&Name::parse(name).expect("a name"));
    assert!(!gives("agent"));
    assert!(gives("terminal") && gives("notes"));
    assert!(!gives("nobody"), "an app there is none of is given nothing");
}

#[test]
fn accepts_sixteen_apps_and_refuses_a_seventeenth() {
    let apps = |count: i64| {
        with_apps(
            (0..count)
                .map(|n| app(&format!("app-{n}"), 600 + n, &[]))
                .collect(),
        )
    };
    assert!(Settings::check(&apps(16), ordinary).is_ok());
    assert_eq!(refusal(&apps(17)).problem, Problem::TooMany);
}

#[test]
fn refuses_names_outside_one_to_thirty_two_lowercase_letters_digits_hyphens_and_underscores() {
    let longest = "a".repeat(32);
    assert!(Settings::check(&with_apps(vec![app(&longest, 600, &[&longest])]), ordinary).is_ok());
    assert!(Settings::check(&with_apps(vec![app("my_app", 600, &["sam_r"])]), ordinary).is_ok());
    let too_long = "a".repeat(33);
    for name in ["", "Agent", "a.b", "a b", "é", too_long.as_str()] {
        let app_name = with_apps(vec![app(name, 600, &[])]);
        assert_eq!(refusal(&app_name).problem, Problem::BadName, "app {name:?}");
        let chat_name = with_apps(vec![app("agent", 600, &[name])]);
        assert_eq!(
            refusal(&chat_name).problem,
            Problem::BadName,
            "chat {name:?}"
        );
    }
}

#[test]
fn allows_the_same_chat_in_different_apps() {
    let declared = with_apps(vec![
        app("agent", 600, &["alex", "sam"]),
        app("terminal", 601, &["alex", "sam"]),
    ]);
    assert!(Settings::check(&declared, ordinary).is_ok());
}

#[test]
fn refuses_a_repeated_app_or_a_chat_repeated_within_an_app() {
    for declared in [
        with_apps(vec![app("agent", 600, &["alex", "alex"])]),
        with_apps(vec![app("agent", 600, &[]), app("agent", 601, &[])]),
    ] {
        assert_eq!(
            refusal(&declared).problem,
            Problem::Repeated,
            "{declared:?}"
        );
    }
}

#[test]
fn requires_a_user_id_that_fits_the_system() {
    let mut missing = app("agent", 600, &[]);
    missing.user_id = None;
    let problem = refusal(&with_apps(vec![missing]));
    assert_eq!(problem.setting, "apps.agent.user_id");
    assert_eq!(problem.problem, Problem::Missing);
    for user_id in [-1, i64::from(u32::MAX) + 1] {
        let declared = with_apps(vec![app("agent", user_id, &[])]);
        assert_eq!(refusal(&declared).problem, Problem::OutOfRange, "{user_id}");
    }
}

#[test]
fn refuses_every_account_that_is_not_a_persons() {
    for account in [
        Account::Root,
        Account::Service,
        Account::Missing,
        Account::Unknown,
    ] {
        let declared = with_apps(vec![app("agent", 600, &[])]);
        let problem = Settings::check(&declared, |_| account).expect_err("refused");
        assert_eq!(problem.setting, "apps.agent.user_id");
        assert_eq!(problem.problem, Problem::NotAPersonsAccount(account));
    }
}

#[test]
fn lets_apps_run_under_a_persons_login_and_share_it() {
    let apps = vec![app("agent", 501, &["alex"]), app("terminal", 501, &["sam"])];

    let settings = Settings::check(&with_apps(apps), |_| Account::Administrator).expect("valid");

    assert_eq!(settings.apps().len(), 2);
}
