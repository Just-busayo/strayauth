//! `strayauth entries`: classify the entries attached to a transaction, offline.

use crate::tx::ContractTx;
use soroban_sdk::xdr::{ScAddress, SorobanAuthorizationEntry, SorobanCredentials};
use strayauth::{Call, Entry, Tie};

/// One attached entry.
#[derive(Debug, PartialEq, Eq)]
pub struct Attached {
    /// Who authorizes it.
    pub authorizer: ScAddress,
    /// Whether the transaction's own signature carries it. Such an entry cannot be taken out of
    /// the transaction, so it is never stray in practice.
    pub by_source: bool,
    /// How it relates to the call.
    pub tie: Tie,
    /// The call it starts at. `None` for a contract creation.
    pub root: Option<Call>,
    /// The last ledger in which it can be used. `None` when the transaction carries it.
    pub expires: Option<u32>,
}

impl Attached {
    /// Whether someone who sees this entry could submit it without the call.
    pub fn is_exposed(&self) -> bool {
        !self.by_source && self.tie != Tie::Tied
    }
}

/// Classify every entry in the transaction.
pub fn classify(tx: &ContractTx) -> Vec<Attached> {
    tx.auth
        .iter()
        .map(|entry| classify_one(tx, entry))
        .collect()
}

fn classify_one(tx: &ContractTx, attached: &SorobanAuthorizationEntry) -> Attached {
    let (authorizer, expires) = match &attached.credentials {
        SorobanCredentials::SourceAccount => (tx.source.clone(), None),
        // The newer kinds also sign the authorizer's address, but still not the transaction's
        // call, so they can be lifted out just the same.
        SorobanCredentials::Address(credentials) | SorobanCredentials::AddressV2(credentials) => (
            credentials.address.clone(),
            Some(credentials.signature_expiration_ledger),
        ),
        SorobanCredentials::AddressWithDelegates(delegated) => {
            let credentials = &delegated.address_credentials;
            (
                credentials.address.clone(),
                Some(credentials.signature_expiration_ledger),
            )
        }
    };
    let entry = Entry {
        authorizer,
        invocation: attached.root_invocation.clone(),
    };
    Attached {
        by_source: expires.is_none(),
        tie: entry.tie(&tx.call),
        root: entry.root(),
        expires,
        authorizer: entry.authorizer,
    }
}

/// What kind of entry this is, in a few words.
pub fn describe(entry: &Attached) -> &'static str {
    match (entry.is_exposed(), entry.by_source, entry.tie) {
        (true, _, Tie::Creation) => "starts at a contract creation",
        (true, _, _) => "can be submitted without the call",
        (false, true, _) => "covered by the transaction signature",
        (false, false, _) => "starts at the call itself",
    }
}

/// The report `strayauth entries` prints.
pub fn text(tx: &ContractTx, attached: &[Attached]) -> String {
    let mut out = format!("call {}\n", tx.call.function());
    if attached.is_empty() {
        out += "  no authorization entries attached; simulate the transaction first\n";
    }
    for entry in attached {
        let mark = if entry.is_exposed() { "STRAY" } else { "ok" };
        let line = format!("{mark:<7}{}", describe(entry));
        let root = match &entry.root {
            Some(call) => format!("{}.{}", call.as_xdr().contract_address, call.function()),
            None => "a contract creation".to_string(),
        };
        out += &format!("  {line}\n           {} signs {root}\n", entry.authorizer);
        if let Some(ledger) = entry.expires {
            out += &format!("           usable until ledger {ledger}\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{
        decode,
        tests::{args, envelope, invoke},
    };
    use soroban_sdk::xdr::{
        ScVal, SorobanAddressCredentials, SorobanAddressCredentialsWithDelegates,
        SorobanAuthorizedFunction, SorobanAuthorizedInvocation, VecM,
    };

    fn address_credentials() -> SorobanAddressCredentials {
        SorobanAddressCredentials {
            address: args(5, "x").contract_address,
            nonce: 1,
            signature_expiration_ledger: 1,
            signature: ScVal::Void,
        }
    }

    fn attached_with(
        credentials: SorobanCredentials,
        function: &str,
    ) -> (ContractTx, Vec<Attached>) {
        let entry = SorobanAuthorizationEntry {
            credentials,
            root_invocation: SorobanAuthorizedInvocation {
                function: SorobanAuthorizedFunction::ContractFn(args(9, function)),
                sub_invocations: VecM::default(),
            },
        };
        let text = envelope(1, None, invoke(args(9, "deposit"), vec![entry]));
        let tx = decode(&text).unwrap();
        let found = classify(&tx);
        (tx, found)
    }

    fn attached(function: &str, by_source: bool) -> Vec<Attached> {
        let credentials = if by_source {
            SorobanCredentials::SourceAccount
        } else {
            SorobanCredentials::Address(address_credentials())
        };
        attached_with(credentials, function).1
    }

    fn assert_address_report(credentials: SorobanCredentials, function: &str, tied: bool) {
        let (tx, found) = attached_with(credentials, function);
        let report = text(&tx, &found);
        let signer = address_credentials().address.to_string();
        assert!(report.contains(&format!("{signer} signs")), "{report}");
        assert!(report.contains("usable until ledger 1"), "{report}");
        if tied {
            assert!(
                report.contains("ok     starts at the call itself"),
                "{report}"
            );
        } else {
            assert!(
                report.contains("STRAY  can be submitted without the call"),
                "{report}"
            );
        }
    }

    #[test]
    fn an_address_entry_for_another_call_is_exposed() {
        let found = attached("transfer", false);
        assert!(found[0].is_exposed());
        assert_eq!(found[0].expires, Some(1));
    }

    #[test]
    fn an_address_entry_for_the_call_is_not() {
        assert!(!attached("deposit", false)[0].is_exposed());
    }

    #[test]
    fn a_source_account_entry_is_never_exposed() {
        let found = attached("transfer", true);
        assert_eq!(found[0].tie, Tie::Stray);
        assert!(!found[0].is_exposed());
        assert_eq!(found[0].expires, None);
    }

    #[test]
    fn an_address_v2_entry_reports_its_signer_and_expiration() {
        for (function, tied) in [("transfer", false), ("deposit", true)] {
            assert_address_report(
                SorobanCredentials::AddressV2(address_credentials()),
                function,
                tied,
            );
        }
    }

    #[test]
    fn an_address_with_delegates_entry_reports_its_signer_and_expiration() {
        for (function, tied) in [("transfer", false), ("deposit", true)] {
            assert_address_report(
                SorobanCredentials::AddressWithDelegates(SorobanAddressCredentialsWithDelegates {
                    address_credentials: address_credentials(),
                    delegates: VecM::default(),
                }),
                function,
                tied,
            );
        }
    }
}
