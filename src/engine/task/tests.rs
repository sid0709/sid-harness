use super::*;

#[test]
fn a_kind_not_listed_follows_the_mode_and_a_kind_listed_stays_as_listed() {
    assert_eq!(Task::new("apply").allowance(Irreversible::Attest), Allowance::Ask);
    let auto = Task::new("apply").allow(Irreversible::Delete, Allowance::Never).with_autonomy(Autonomy::Auto);
    assert_eq!(auto.allowance(Irreversible::Attest), Allowance::Auto);
    assert_eq!(auto.allowance(Irreversible::Pay), Allowance::Auto);
    assert_eq!(auto.allowance(Irreversible::Delete), Allowance::Never);
    // Auto mode stops only for what a person alone can do; ask mode also for a decision.
    assert_eq!(auto.persistence.stop_for, Persistence::relentless().stop_for);
    assert!(!auto.may_stop_for(StopReason::Decision));
    assert!(Task::new("apply").may_stop_for(StopReason::Decision));
    // A person who takes no part is not asked for a detail they have: the run leaves the field. Ask mode still asks.
    assert!(!auto.may_stop_for(StopReason::MissingDetail));
    assert!(Task::new("apply").may_stop_for(StopReason::MissingDetail));
    assert_eq!(Autonomy::of(" Auto "), Some(Autonomy::Auto));
    assert_eq!(Autonomy::of("whatever"), None);
    assert_eq!(Autonomy::of("steps"), Some(Autonomy::Steps));
}

#[test]
fn a_yes_kept_for_a_site_lets_an_ask_go_there_and_a_never_stays_never() {
    let mut task = Task::new("apply");
    task.grants.remember("https://acme.myworkdayjobs.com/apply", "", Irreversible::Attest, "2026-10-27", "apply");
    let (other, elsewhere) = ("https://other.myworkdayjobs.com/x", "https://other.example.com/x");
    assert_eq!(task.allowance_on(other, other, Irreversible::Attest), Allowance::Auto);
    assert_eq!(task.allowance_on(elsewhere, elsewhere, Irreversible::Attest), Allowance::Ask);
    assert_eq!(task.allowance_on(other, other, Irreversible::Pay), Allowance::Ask);
    let task = task.allow(Irreversible::Attest, Allowance::Never);
    assert_eq!(task.allowance_on(other, other, Irreversible::Attest), Allowance::Never);
}

#[test]
fn step_by_step_asks_each_time_and_keeps_no_yes_from_an_earlier_run() {
    let mut task = Task::new("apply").with_autonomy(Autonomy::Steps);
    task.grants.remember("https://acme.myworkdayjobs.com/apply", "", Irreversible::Attest, "2026-10-27", "apply");
    let other = "https://other.myworkdayjobs.com/x";
    assert_eq!(task.allowance(Irreversible::Send), Allowance::Ask);
    assert_eq!(task.allowance_on(other, other, Irreversible::Attest), Allowance::Ask);
    // It pushes no harder than ask mode: a decision may still stop the run for the person.
    assert!(task.may_stop_for(StopReason::Decision));
}
