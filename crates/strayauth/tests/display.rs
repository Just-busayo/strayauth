//! The printed report is what people read first, so its wording is tested.

mod common;

#[test]
fn a_broken_finding_names_the_call_the_rule_and_the_numbers() {
    let text = common::deposit(common::loose, 100)
        .invariant("tokens held equal shares issued", common::backed)
        .watch("user tokens", |env, s| {
            common::balance(env, &s.token, &s.user)
        })
        .run()
        .unwrap()
        .to_string();
    for expected in [
        ".deposit\n",
        "  BROKEN   ",
        ".transfer; submitted alone it breaks:",
        "tokens held equal shares issued",
        "user tokens: 1000 before, 900 as intended, 900 after the replay",
        "the call the user signed for no longer works",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
}

#[test]
fn a_tied_call_reads_as_ok() {
    let text = common::deposit(common::tied, 100)
        .run()
        .unwrap()
        .to_string();
    assert!(text.contains("  ok       "), "{text}");
    assert!(
        !text.contains("DETACHED") && !text.contains("BROKEN"),
        "{text}"
    );
}

/// Every address in `text` as the default form shows it.
fn shortened(text: &str) -> String {
    let is_letter = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit();
    let words = text.split_inclusive(|c| !is_letter(c));
    let short = |word: &str| match word.trim_end_matches(|c| !is_letter(c)) {
        address if address.len() == 56 => {
            format!("{}…{}{}", &address[..4], &address[52..], &word[56..])
        }
        _ => word.to_string(),
    };
    words.map(short).collect()
}

#[test]
fn the_alternate_form_prints_every_address_in_full() {
    let report = common::deposit(common::loose, 100).run().unwrap();
    let (short, full) = (report.to_string(), format!("{report:#}"));
    assert!(short.contains('…') && !full.contains('…'), "{full}");
    let finding = &report.findings[0];
    let (user, token) = (&finding.entry.authorizer, finding.entry.root().unwrap());
    let (vault, token) = (
        &report.call.as_xdr().contract_address,
        &token.as_xdr().contract_address,
    );
    for expected in [
        format!("call {vault}.deposit\n"),
        format!("  DETACHED {user} signs {token}.transfer; "),
        format!("never written: {vault} Shares({user})\n"),
    ] {
        assert!(full.contains(&expected), "missing {expected:?} in:\n{full}");
    }
    // Nothing else differs. A transfer names its whole recipient in both forms.
    assert_eq!(shortened(&full), shortened(&short));
}

#[test]
fn addresses_are_shortened() {
    let report = common::deposit(common::tied, 100).run().unwrap();
    let full = report.findings[0].entry.authorizer.to_string();
    let text = report.to_string();
    assert!(!text.contains(&full));
    assert!(text.contains(&full[..4]));
}

#[test]
fn a_stray_transfer_shows_how_much_goes_to_whom() {
    let report = common::deposit(common::loose, 100).run().unwrap();
    let vault = report.call.as_xdr().contract_address.to_string();
    let text = report.to_string();
    assert!(
        text.contains(&format!("\n             transfers 100 to {vault}\n")),
        "{text}"
    );
}

#[test]
fn the_users_own_call_has_no_arguments_line() {
    let text = common::deposit(common::tied, 100)
        .run()
        .unwrap()
        .to_string();
    assert!(
        !text.contains("transfers ") && !text.contains("with "),
        "{text}"
    );
}
