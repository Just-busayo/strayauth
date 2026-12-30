//! Compare what the whole call writes with what a detached part writes.

use crate::probe::shown;
use soroban_sdk::{
    xdr::{ContractDataDurability, LedgerEntryData, LedgerKey, ScAddress, ScBytes, ScVal},
    Env,
};
use std::collections::{BTreeMap, BTreeSet};

/// How a ledger entry ends up differently when only part of the call is submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The whole call writes this entry. The detached part does not.
    Missing,
    /// The detached part writes this entry. The whole call does not.
    Extra,
    /// Both write this entry, with different values.
    Changed,
}

/// One ledger entry that ends up differently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// Which entry.
    pub key: LedgerKey,
    /// How it differs.
    pub kind: Kind,
    /// Its values, when each of them is a whole number or missing.
    pub numbers: Option<Numbers>,
}

/// The whole numbers a ledger entry holds at three moments, in decimal. `None` means that the entry
/// does not exist then, which is not the same as 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// Before the call.
    pub before: Option<String>,
    /// After the whole call.
    pub intended: Option<String>,
    /// After the replay.
    pub detached: Option<String>,
}

impl std::fmt::Display for Numbers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let show = |number: &Option<String>| number.clone().unwrap_or_else(|| "none".to_string());
        write!(
            f,
            "{} before, {} as intended, {} after the replay",
            show(&self.before),
            show(&self.intended),
            show(&self.detached)
        )
    }
}

/// What an entry holds, or `None` when it does not exist.
type Held = Option<LedgerEntryData>;

/// What was written to one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Write {
    old: Held,
    /// `None` when the entry was deleted.
    new: Held,
}

/// Every entry that was written.
pub(crate) type Writes = BTreeMap<LedgerKey, Write>;
/// Every entry the host has seen, or `None` where it found or left nothing.
pub(crate) type State = BTreeMap<LedgerKey, Option<LedgerEntryData>>;

pub(crate) fn read(env: &Env) -> State {
    let now = env.ledger().sequence();
    let saved = env.to_ledger_snapshot().ledger_entries.into_iter();
    let mut state: State = saved
        .map(|(key, (entry, until))| {
            let held = (!has_expired(&key, until, now)).then_some(entry.data);
            (*key, held)
        })
        .collect();
    for (key, found) in env.host().get_stored_entries().unwrap_or_default() {
        let held = found
            .filter(|(_, until)| !has_expired(&key, *until, now))
            .map(|(entry, _)| entry.data.clone());
        state.insert((*key).clone(), held);
    }
    state.retain(|key, _| !is_nonce(key));
    state
}

/// Whether the entry is gone because its lifetime ended. That happens to temporary entries only. The
/// host still stores the old value, but no contract can read it. Other entries can be restored.
pub(crate) fn has_expired(key: &LedgerKey, live_until: Option<u32>, now: u32) -> bool {
    is_temporary(key) && live_until.is_some_and(|until| until < now)
}

fn is_temporary(key: &LedgerKey) -> bool {
    matches!(key, LedgerKey::ContractData(data) if data.durability == ContractDataDurability::Temporary)
}

/// The first entry that is not the same in both states.
pub(crate) fn first_difference(first: &State, second: &State) -> Option<String> {
    let mut keys = first.keys().chain(second.keys());
    keys.find(|key| first.get(key) != second.get(key))
        .map(|key| describe(key, false))
}

/// Every replay spends a nonce. That is bookkeeping, not an effect of the call.
fn is_nonce(key: &LedgerKey) -> bool {
    matches!(key, LedgerKey::ContractData(data) if matches!(data.key, ScVal::LedgerKeyNonce(_)))
}

/// Entries whose value changed between two states. Lifetime extensions alone are not changes.
///
/// With an on-demand source, an entry first appears in the state when something reads it.
/// `original` says what such an entry held on the ledger, so that reading is not taken for
/// writing.
pub(crate) fn writes(
    before: &State,
    after: &State,
    original: impl Fn(&LedgerKey) -> Option<LedgerEntryData>,
) -> Writes {
    after
        .iter()
        .filter_map(|(key, new)| {
            let old = match before.get(key) {
                Some(old) => old.clone(),
                None => original(key),
            };
            let new = new.clone();
            (old != new).then(|| (key.clone(), Write { old, new }))
        })
        .collect()
}

/// `delayed` says that the part was submitted in a later ledger than the whole call.
pub(crate) fn differences(
    whole: &Writes,
    part: &Writes,
    delayed: bool,
) -> std::vec::Vec<Difference> {
    let keys: BTreeSet<&LedgerKey> = whole.keys().chain(part.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            // An entry that one of the two did not write still holds its old value there.
            let (kind, [before, intended, detached]) = match (whole.get(key), part.get(key)) {
                (Some(a), Some(b)) if a.new == b.new => return None,
                (Some(a), Some(b)) => (Kind::Changed, [&a.old, &a.new, &b.new]),
                (Some(a), None) => (Kind::Missing, [&a.old, &a.new, &a.old]),
                (None, Some(b)) => (Kind::Extra, [&b.old, &b.old, &b.new]),
                (None, None) => return None,
            };
            // Unless it is temporary and expired during the delay.
            let known = kind == Kind::Changed || !delayed || !is_temporary(key);
            Some(Difference {
                key: key.clone(),
                kind,
                numbers: known.then(|| numbers(before, intended, detached)).flatten(),
            })
        })
        .collect()
}

/// The three values, unless one of them is something else than a whole number.
fn numbers(before: &Held, intended: &Held, detached: &Held) -> Option<Numbers> {
    let read = |held: &Held| match held {
        None => Some(None),
        Some(LedgerEntryData::ContractData(data)) => whole_number(&data.val).map(Some),
        Some(_) => None,
    };
    Some(Numbers {
        before: read(before)?,
        intended: read(intended)?,
        detached: read(detached)?,
    })
}

pub(crate) fn whole_number(value: &ScVal) -> Option<String> {
    Some(match value {
        ScVal::U32(n) => n.to_string(),
        ScVal::I32(n) => n.to_string(),
        ScVal::U64(n) => n.to_string(),
        ScVal::I64(n) => n.to_string(),
        ScVal::U128(n) => n.to_string(),
        ScVal::I128(n) => n.to_string(),
        ScVal::U256(n) => n.to_string(),
        ScVal::I256(n) => n.to_string(),
        _ => return None,
    })
}

impl Difference {
    /// A short name for the entry, such as `CAAA…ITA4 Shares(CAAA…D2KM)`.
    pub fn entry(&self) -> String {
        describe(&self.key, false)
    }
}

/// `{}` shortens addresses, and `{:#}` prints them in full.
impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let entry = describe(&self.key, f.alternate());
        match self.kind {
            Kind::Missing => write!(f, "never written: {entry}"),
            Kind::Extra => write!(f, "written only by the replay: {entry}"),
            Kind::Changed => write!(f, "written with another value: {entry}"),
        }
    }
}

fn describe(key: &LedgerKey, in_full: bool) -> String {
    match key {
        LedgerKey::ContractData(data) => {
            format!(
                "{} {}",
                shown(&data.contract, in_full),
                value(&data.key, in_full)
            )
        }
        LedgerKey::Account(account) => {
            format!(
                "account {}",
                shown(&ScAddress::Account(account.account_id.clone()), in_full)
            )
        }
        LedgerKey::Trustline(line) => {
            format!(
                "trustline of {}",
                shown(&ScAddress::Account(line.account_id.clone()), in_full)
            )
        }
        LedgerKey::ContractCode(_) => "contract code".to_string(),
        other => other.name().to_string(),
    }
}

/// A storage key the way its author wrote it: `Shares(CAAA…D2KM)`. Reports use it for arguments too.
pub(crate) fn value(v: &ScVal, in_full: bool) -> String {
    match v {
        ScVal::Symbol(s) => s.0.to_utf8_string_lossy(),
        ScVal::String(s) => format!("{:?}", s.0.to_utf8_string_lossy()),
        ScVal::Address(a) => shown(a, in_full),
        ScVal::Bool(b) => b.to_string(),
        ScVal::U32(n) => n.to_string(),
        ScVal::I32(n) => n.to_string(),
        ScVal::U64(n) => n.to_string(),
        ScVal::I64(n) => n.to_string(),
        ScVal::U128(n) => n.to_string(),
        ScVal::I128(n) => n.to_string(),
        ScVal::Bytes(bytes) => short_bytes(bytes),
        ScVal::LedgerKeyContractInstance => "instance storage".to_string(),
        ScVal::Vec(Some(items)) => {
            let rest = |from: usize| {
                items
                    .iter()
                    .skip(from)
                    .map(|item| value(item, in_full))
                    .collect::<std::vec::Vec<_>>()
                    .join(", ")
            };
            match items.first() {
                Some(ScVal::Symbol(name)) if items.len() > 1 => {
                    format!("{}({})", name.0.to_utf8_string_lossy(), rest(1))
                }
                Some(ScVal::Symbol(name)) => name.0.to_utf8_string_lossy(),
                _ => format!("[{}]", rest(0)),
            }
        }
        other => other.name().to_string(),
    }
}

fn short_bytes(bytes: &ScBytes) -> String {
    let full: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    match (full.get(..4), full.get(full.len().saturating_sub(4)..)) {
        (Some(head), Some(tail)) if full.len() > 8 => format!("{head}…{tail}"),
        _ => full,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::xdr::{
        ContractDataEntry, ContractId, ExtensionPoint, Hash, Int128Parts, Int256Parts,
        LedgerKeyContractData, ScBytes, ScSymbol, UInt128Parts, UInt256Parts,
    };

    fn symbol(name: &str) -> ScVal {
        ScVal::Symbol(ScSymbol(name.try_into().unwrap()))
    }

    fn key(k: ScVal) -> LedgerKey {
        LedgerKey::ContractData(LedgerKeyContractData {
            contract: ScAddress::Contract(ContractId(Hash([1; 32]))),
            key: k,
            durability: ContractDataDurability::Persistent,
        })
    }

    fn state(items: &[(&str, u32)]) -> State {
        let entry = |name: &str, n: u32| {
            LedgerEntryData::ContractData(ContractDataEntry {
                ext: ExtensionPoint::V0,
                contract: ScAddress::Contract(ContractId(Hash([1; 32]))),
                key: symbol(name),
                durability: ContractDataDurability::Persistent,
                val: ScVal::U32(n),
            })
        };
        items
            .iter()
            .map(|(name, n)| (key(symbol(name)), Some(entry(name, *n))))
            .collect()
    }

    fn nothing(_: &LedgerKey) -> Option<LedgerEntryData> {
        None
    }

    #[test]
    fn only_changed_entries_are_writes() {
        let mut after = state(&[("a", 1), ("b", 2)]);
        after.insert(key(symbol("c")), None);
        let found = writes(&state(&[("a", 1), ("b", 1), ("c", 1)]), &after, nothing);
        assert_eq!(found.len(), 2);
        assert_eq!(found[&key(symbol("c"))].new, None, "a deletion is a write");
    }

    #[test]
    fn an_entry_that_was_only_loaded_is_not_a_write() {
        let ledger = state(&[("read", 1), ("written", 1), ("deleted", 1)]);
        let mut after = state(&[("read", 1), ("written", 2)]);
        after.insert(key(symbol("deleted")), None);
        after.insert(key(symbol("looked for")), None);
        let found = writes(&state(&[]), &after, |key| {
            ledger.get(key).cloned().flatten()
        });
        let names: std::vec::Vec<_> = found.keys().cloned().collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&key(symbol("written"))));
        assert!(names.contains(&key(symbol("deleted"))));
    }

    #[test]
    fn every_kind_of_difference_is_found_and_equal_writes_are_not() {
        let start = state(&[]);
        let whole = writes(
            &start,
            &state(&[("same", 1), ("changed", 1), ("missing", 1)]),
            nothing,
        );
        let part = writes(
            &start,
            &state(&[("same", 1), ("changed", 2), ("extra", 1)]),
            nothing,
        );
        let kinds: BTreeMap<String, Kind> = differences(&whole, &part, false)
            .into_iter()
            .map(|d| (describe(&d.key, false), d.kind))
            .collect();
        assert_eq!(kinds.len(), 3);
        let of = |name: &str| *kinds.iter().find(|(k, _)| k.ends_with(name)).unwrap().1;
        assert_eq!(of("changed"), Kind::Changed);
        assert_eq!(of("missing"), Kind::Missing);
        assert_eq!(of("extra"), Kind::Extra);
    }

    #[test]
    fn whole_numbers_of_every_size_are_read() {
        let max = u64::MAX;
        for (value, expected) in [
            (ScVal::U32(u32::MAX), "4294967295"),
            (ScVal::I32(i32::MIN), "-2147483648"),
            (ScVal::U64(max), "18446744073709551615"),
            (ScVal::I64(i64::MIN), "-9223372036854775808"),
            (
                ScVal::U128(UInt128Parts { hi: max, lo: max }),
                "340282366920938463463374607431768211455",
            ),
            (ScVal::I128(Int128Parts { hi: -1, lo: max }), "-1"),
            (
                ScVal::I128(Int128Parts { hi: 1, lo: 0 }),
                "18446744073709551616",
            ),
            (
                ScVal::U256(UInt256Parts {
                    hi_hi: max,
                    hi_lo: max,
                    lo_hi: max,
                    lo_lo: max,
                }),
                "115792089237316195423570985008687907853269984665640564039457584007913129639935",
            ),
            (
                ScVal::I256(Int256Parts {
                    hi_hi: i64::MIN,
                    hi_lo: 0,
                    lo_hi: 0,
                    lo_lo: 0,
                }),
                "-57896044618658097711785492504343953926634992332820282019728792003956564819968",
            ),
        ] {
            assert_eq!(whole_number(&value).as_deref(), Some(expected));
        }
        for other in [
            ScVal::Bool(true),
            ScVal::Map(None),
            symbol("a"),
            ScVal::Void,
        ] {
            assert_eq!(whole_number(&other), None, "{other:?}");
        }
    }

    #[test]
    fn storage_keys_read_like_the_source() {
        let pair = ScVal::Vec(Some(
            vec![symbol("Order"), ScVal::U64(7)].try_into().unwrap(),
        ));
        let unit = ScVal::Vec(Some(vec![symbol("Shop")].try_into().unwrap()));
        let list = ScVal::Vec(Some(
            vec![ScVal::U32(1), ScVal::Bool(true)].try_into().unwrap(),
        ));
        assert_eq!(value(&pair, false), "Order(7)");
        assert_eq!(value(&unit, false), "Shop");
        assert_eq!(value(&list, false), "[1, true]");
        assert_eq!(
            value(&ScVal::U128(UInt128Parts { hi: 1, lo: 0 }), false),
            "18446744073709551616"
        );
        assert_eq!(
            value(&ScVal::I128(Int128Parts { hi: -1, lo: 0 }), false),
            "-18446744073709551616"
        );
        assert_eq!(
            value(
                &ScVal::Bytes(ScBytes(vec![1, 2, 3].try_into().unwrap())),
                false
            ),
            "010203"
        );
        assert_eq!(
            value(
                &ScVal::Bytes(ScBytes(vec![0, 1, 2, 3, 4, 5].try_into().unwrap())),
                false
            ),
            "0001…0405"
        );
        assert_eq!(
            value(&ScVal::LedgerKeyContractInstance, false),
            "instance storage"
        );
    }
}
