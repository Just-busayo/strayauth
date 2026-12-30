//! An entry that is refused alone may work after an earlier stray entry was submitted.

use soroban_sdk::{
    contract, contractclient, contractimpl, testutils::Address as _, Address, Env, IntoVal,
};
use strayauth::{Call, Probe, Report, Skip, Verdict};

/// `take` works only once `allow` was called, the shape of an approval and a spend.
#[contract]
struct Gate;

#[contractimpl]
impl Gate {
    pub fn allow(env: Env, user: Address) {
        user.require_auth();
        env.storage().instance().set(&0_u32, &true);
    }

    pub fn take(env: Env, user: Address) {
        user.require_auth();
        assert!(env.storage().instance().has(&0_u32), "not allowed yet");
        env.storage().instance().set(&1_u32, &1_i128);
    }

    pub fn taken(env: Env) -> i128 {
        env.storage().instance().get(&1_u32).unwrap_or(0)
    }
}

#[contractclient(name = "Steps")]
#[allow(dead_code)] // Only the generated client is used.
trait StepsInterface {
    fn allow(env: Env, user: Address);
    fn take(env: Env, user: Address);
}

#[contract]
struct Wrapper;

#[contractimpl]
impl Wrapper {
    pub fn both(env: Env, gate: Address, user: Address) {
        let steps = Steps::new(&env, &gate);
        steps.allow(&user);
        steps.take(&user);
    }

    pub fn only_take(env: Env, gate: Address, user: Address, other: Address) {
        let steps = Steps::new(&env, &gate);
        env.storage().instance().set(&0_u32, &other);
        steps.allow(&user);
        steps.take(&other);
    }
}

fn run(function: &'static str) -> Report {
    Probe::new(
        |env| env.register(Gate, ()),
        move |env, gate| {
            let wrapper = env.register(Wrapper, ());
            let (a, b) = (Address::generate(env), Address::generate(env));
            let args = match function {
                "both" => (gate, a).into_val(env),
                _ => (gate, a, b).into_val(env),
            };
            Call::new(env, &wrapper, function, args).unwrap()
        },
    )
    .watch("taken", |env, gate| GateClient::new(env, gate).taken())
    .run()
    .unwrap()
}

#[test]
fn a_spend_that_needs_an_approval_is_found() {
    let report = run("both");
    assert_eq!(report.findings.len(), 2);
    let [allow, take] = &report.findings[..] else {
        panic!("two entries expected")
    };
    assert_eq!((&allow.verdict, allow.after.len()), (&Verdict::Detached, 0));
    assert_eq!(take.verdict, Verdict::Detached);
    assert_eq!(take.after, [0]);
    assert_eq!(take.watched[0].detached, 1);
    assert!(report
        .to_string()
        .contains("after 1 earlier stray entry went first"));
}

#[test]
fn entries_of_two_people_combine() {
    let report = run("only_take");
    let take = &report.findings[1];
    assert_ne!(take.entry.authorizer, report.findings[0].entry.authorizer);
    assert_eq!(take.after, [0]);
}

/// `take` needs `allow` and is blocked by `lock`. The call itself lifts the lock before it takes, with an
/// authorization of its own that no signed entry carries.
#[contract]
struct Latch;

#[contractimpl]
impl Latch {
    pub fn allow(env: Env, user: Address) {
        user.require_auth();
        env.storage().instance().set(&0_u32, &true);
    }

    pub fn lock(env: Env, user: Address) {
        user.require_auth();
        env.storage().instance().set(&2_u32, &true);
    }

    pub fn unlock(env: Env, by: Address) {
        by.require_auth();
        env.storage().instance().remove(&2_u32);
    }

    pub fn take(env: Env, user: Address) {
        user.require_auth();
        assert!(env.storage().instance().has(&0_u32), "not allowed yet");
        assert!(!env.storage().instance().has(&2_u32), "locked");
        env.storage().instance().set(&1_u32, &1_i128);
    }

    pub fn taken(env: Env) -> i128 {
        env.storage().instance().get(&1_u32).unwrap_or(0)
    }
}

#[contractclient(name = "LatchSteps")]
#[allow(dead_code)] // Only the generated client is used.
trait LatchInterface {
    fn allow(env: Env, user: Address);
    fn lock(env: Env, user: Address);
    fn unlock(env: Env, by: Address);
    fn take(env: Env, user: Address);
}

#[contract]
struct LatchUser;

#[contractimpl]
impl LatchUser {
    pub fn run(env: Env, latch: Address, user: Address) {
        let steps = LatchSteps::new(&env, &latch);
        steps.allow(&user);
        steps.lock(&user);
        steps.unlock(&env.current_contract_address());
        steps.take(&user);
    }
}

fn latch(max_orders: Option<usize>) -> Report {
    let mut probe = Probe::new(
        |env| env.register(Latch, ()),
        |env, latch| {
            let caller = env.register(LatchUser, ());
            let args = (latch, Address::generate(env)).into_val(env);
            Call::new(env, &caller, "run", args).unwrap()
        },
    )
    .watch("taken", |env, latch| LatchClient::new(env, latch).taken());
    if let Some(replays) = max_orders {
        probe = probe.max_orders(replays);
    }
    probe.run().unwrap()
}

#[test]
fn a_take_that_needs_the_approval_but_not_the_lock_is_found() {
    let report = latch(None);
    assert_eq!(report.findings.len(), 3, "{report}");
    let take = &report.findings[2];
    // After every earlier entry, the lock refuses it. That used to be the last try.
    assert_eq!(take.verdict, Verdict::Detached, "{report}");
    // The shortest combination that works: the approval alone.
    assert_eq!(take.after, [0]);
    assert_eq!(take.watched[0].detached, 1);
}

#[test]
fn when_the_limit_is_reached_the_entry_is_not_checked() {
    let report = latch(Some(0));
    assert_eq!(
        report.findings[2].verdict,
        Verdict::Skipped(Skip::TooManyOrders(0))
    );
    let text = report.to_string();
    assert!(text.contains("  SKIPPED  "), "{text}");
    assert!(text.contains("raise it with `max_orders`"), "{text}");
}

#[test]
fn one_replay_is_enough_when_the_first_order_works() {
    let take = &latch(Some(1)).findings[2];
    assert_eq!(
        (&take.verdict, &take.after[..]),
        (&Verdict::Detached, &[0][..])
    );
}

#[test]
fn the_approval_and_the_lock_work_alone() {
    let report = latch(None);
    for finding in &report.findings[..2] {
        assert_eq!(finding.verdict, Verdict::Detached, "{report}");
        assert!(finding.after.is_empty(), "{report}");
    }
}
