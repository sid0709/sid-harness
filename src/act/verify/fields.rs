//! A narrow proof for an ordinary fill batch. Formatted or ambiguous values,
//! prose expectations, and the final check before a submission stay with the checker.
use super::*;
use crate::check::{Node, Test};
use std::collections::HashSet;

pub(super) fn exact(s: &Session, obs: &Observation, expect: &str) -> bool {
    if !expect.starts_with(action::COMBINED_CHECK_PREFIX)
        || !s.task.dom_mode()
        || s.expect_url.is_empty()
        || s.expect_url != crate::observe::without_fragment(&obs.url)
        || !obs
            .load
            .as_ref()
            .is_some_and(|l| l.drawn && l.idle && !l.stalled)
        || s.pending_check.is_some()
        || s.plan.first().is_some_and(|batch| {
            batch.actions.iter().any(|a| {
                a.commits
                    || a.commit != Commit::None
                    || !matches!(a.kind, Kind::Scroll { .. } | Kind::Read | Kind::Capture { .. } | Kind::Download { .. })
            })
        })
        || crate::skill::verification::detect(obs).is_some_and(|v| v.blocked())
    {
        return false;
    }
    let Some(page) = &obs.page else { return false };
    if page.nodes.iter().any(|n| {
        matches!(n.role.as_str(), "alert" | "alertdialog" | "dialog")
            || n.states.iter().any(|s| s == "invalid")
    }) {
        return false;
    }
    let Some(checks) = Check::parse_combined(expect) else {
        return false;
    };
    if checks.len() < 2
        || obs.results.len() < checks.len()
        || obs.results.len() > 2 * checks.len()
        || obs
            .results
            .iter()
            .any(|r| !r.ok || r.skipped || r.held || r.unreached || r.opened.is_some())
    {
        return false;
    }
    let mut seen = HashSet::new();
    let mut results = obs.results.iter();
    for check in checks {
        let mut next = || results.next().and_then(|r| s.by_id.get(&r.id));
        let Some(first) = next() else { return false };
        let Some(target) = &first.target else {
            return false;
        };
        let fill = if matches!(&first.kind, Kind::Click { modifiers, .. } if modifiers.is_empty()) {
            let Some(fill) = next() else { return false };
            if fill.target.as_ref().is_some_and(|other| other != target) {
                return false;
            }
            fill
        } else {
            first
        };
        let (text, choice) = match &fill.kind {
            Kind::Type {
                text,
                secret: false,
                vault: None,
            } => (text, false),
            Kind::Choose { option, .. } => (option, true),
            _ => return false,
        };
        let Some(Node::Ref(want)) = check.node else {
            return false;
        };
        let (Test::Typed(value) | Test::Value(value)) = check.test else {
            return false;
        };
        if [first, fill]
            .iter()
            .any(|a| a.commit != Commit::None || a.commits)
            || want.nth.is_some()
            || !want.section.is_empty()
            || want.name.trim().is_empty()
            || want.role != if choice { "combobox" } else { "textbox" }
            || want.role != target.role
            || want.name != target.name
            || target.nth != 0
            || !seen.insert(target.id)
            || text.is_empty()
            || &value != text
            || text.trim() != text
        {
            return false;
        }
        let mut nodes = page
            .nodes
            .iter()
            .filter(|n| n.role == want.role && n.name == want.name);
        let Some(node) = nodes.next() else {
            return false;
        };
        if nodes.next().is_some()
            || node.frame != target.frame
            || node.opaque
            || !choice && !matches!(node.kind.as_str(), "text" | "email" | "tel" | "url")
            || node.w <= 0.
            || node.h <= 0.
            || node.value != value
            || node
                .states
                .iter()
                .any(|s| matches!(s.as_str(), "disabled" | "hidden" | "readonly"))
        {
            return false;
        }
    }
    results.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        observe::PageLoad,
        page::{PageMap, PageNode},
        profile::Profile,
        run::Config,
        task::{Mode, Task},
        testing::{Asked, Replying, look},
    };

    const PLAN: &str = r#"{"status":"working","message":"Filling the form.","actions":[
        {"kind":"click","target":1,"check":"[1] focused"},
        {"kind":"type","text":"River","check":"[1] value=\"River\""},
        {"kind":"click","target":2,"check":"[2] focused"},
        {"kind":"type","text":"Oak","check":"[2] value=\"Oak\""},
        {"kind":"scroll","dy":300}]}"#;

    fn form(done: bool) -> Observation {
        let ids: &[&str] = if done {
            &["s1a1", "s1a2", "s1a3", "s1a4"]
        } else {
            &[]
        };
        let mut obs = look(done, ids);
        obs.url = "https://forms.example/booking".into();
        obs.load = Some(PageLoad {
            drawn: true,
            idle: true,
            ..Default::default()
        });
        obs.page = Some(PageMap {
            nodes: [("Origin", "River"), ("Destination", "Oak")]
                .iter()
                .enumerate()
                .map(|(i, (label, value))| PageNode {
                    id: i as u32 + 1,
                    role: "textbox".into(),
                    name: label.to_string(),
                    kind: "text".into(),
                    value: if done {
                        value.to_string()
                    } else {
                        String::new()
                    },
                    x: 8.,
                    y: 4. + 20. * i as f64,
                    w: 40.,
                    h: 12.,
                    ..Default::default()
                })
                .collect(),
        });
        obs
    }

    #[test]
    fn exact_fields_need_no_model_before_scrolling() {
        let (model, calls) = Replying::new(PLAN);
        let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(
            Config {
                defer_checks: false,
                ..Default::default()
            },
            model,
        )
        .with_decider(decider);
        let mut task = Task::new("Fill the route and scroll down");
        task.mode = Mode::Dom;
        let id = agent.start(task, Profile::default());
        let first = agent.step(&id, form(false)).unwrap();
        assert_eq!(first.actions.len(), 4, "{:?}", first.dropped);
        let obs = form(true);
        {
            let session = agent.session(&id).unwrap();
            let mut s = session.lock().unwrap();
            assert!(
                exact(&s, &obs, &s.verify),
                "{:?} {:?} {:?}",
                s.verify,
                s.by_id,
                s.expect_url
            );
            for change in 0..8 {
                let mut bad = obs.clone();
                let nodes = &mut bad.page.as_mut().unwrap().nodes;
                match change {
                    0 => nodes[0].value.clear(),
                    1 => nodes[0].kind = "password".into(),
                    2 => nodes[1].states.push("invalid".into()),
                    3 => nodes.push(nodes[0].clone()),
                    4 => bad.results[1].skipped = true,
                    5 => bad.load.as_mut().unwrap().idle = false,
                    6 => bad.url.push_str("/other"),
                    _ => nodes[0].frame = 5,
                }
                assert!(!exact(&s, &bad, &s.verify), "change {change}");
            }
            s.plan[0].actions[0].commit = Commit::Next;
            assert!(!exact(&s, &obs, &s.verify));
            s.plan[0].actions[0].commit = Commit::None;
        }
        let before = states.lock().unwrap().len();
        let second = agent.step(&id, obs).unwrap();
        assert!(
            matches!(
                second.actions.first().map(|a| &a.kind),
                Some(Kind::Scroll { .. })
            ),
            "{:?}",
            second.dropped
        );
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(
            states.lock().unwrap().len(),
            before,
            "no checker call after filling the fields"
        );
    }

    // Scripted observations keep the measured quantity here to model calls, independent of the network.
    #[test]
    fn one_plan_across_different_form_layouts() {
        use serde_json::json;
        let cases: &[(&str, &[(&str, &str, &str)])] = &[
            (
                "profile",
                &[
                    ("Display name", "text", "Alex"),
                    ("Contact", "email", "test@example.org"),
                ],
            ),
            (
                "booking",
                &[
                    ("Pickup", "text", "North"),
                    ("Destination", "text", "South"),
                    ("Phone", "tel", "5550101"),
                ],
            ),
            (
                "delivery",
                &[
                    ("Address", "text", "10 Main"),
                    ("City", "text", "Denver"),
                    ("Postal code", "text", "80202"),
                ],
            ),
            (
                "application",
                &[
                    ("Organisation", "text", "Studio"),
                    ("Website", "url", "https://studio.example/"),
                ],
            ),
            (
                "registration",
                &[
                    ("이름", "text", "예시"),
                    ("소속", "text", "개발팀"),
                    ("이메일", "email", "sample@example.org"),
                ],
            ),
        ];
        for &(route, fields) in cases {
            let mut before = form(false);
            before.url = format!("https://{route}.example/form");
            let mut actions = Vec::new();
            let mut nodes = Vec::new();
            for (i, &(name, kind, value)) in fields.iter().enumerate() {
                let id = (i + 1) as u32;
                nodes.push(PageNode {
                    id,
                    name: name.into(),
                    role: "textbox".into(),
                    kind: kind.into(),
                    x: 5.,
                    y: 2. + 18. * i as f64,
                    w: 50.,
                    h: 12.,
                    ..Default::default()
                });
                actions.push(json!({"kind":"click","target":id}));
                actions.push(
                    json!({"kind":"type","text":value,"check":format!("[{id}] value={value:?}")}),
                );
            }
            actions.push(json!({"kind":"scroll","dy":300}));
            before.page = Some(PageMap { nodes });
            let reply = json!({"status":"working","message":"Filling.","actions":actions});
            let (model, calls) = Replying::new(&reply.to_string());
            let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
            let agent = Agent::new(Config::default(), model).with_decider(decider);
            let mut task = Task::new("Complete the visible fields and scroll");
            task.mode = Mode::Hybrid;
            let id = agent.start(task, Profile::default());
            let first = agent.step(&id, before.clone()).unwrap();
            assert_eq!(
                first.actions.len(),
                2 * fields.len(),
                "{route}: {:?}",
                first.dropped
            );
            let mut after = before;
            for (node, field) in after.page.as_mut().unwrap().nodes.iter_mut().zip(fields) {
                node.value = field.2.into();
            }
            after.results = first
                .actions
                .iter()
                .map(|a| ActionResult {
                    id: a.id.clone(),
                    ok: true,
                    ..Default::default()
                })
                .collect();
            let n = states.lock().unwrap().len();
            let next = agent.step(&id, after).unwrap();
            assert!(
                matches!(
                    next.actions.first().map(|a| &a.kind),
                    Some(Kind::Scroll { .. })
                ),
                "{route}"
            );
            assert_eq!(calls.lock().unwrap().len(), 1, "{route}");
            assert_eq!(states.lock().unwrap().len(), n, "{route}");
        }
    }

    #[test]
    fn direct_form_with_a_choice_runs_in_one_plan_and_checks_every_value() {
        let plan = r#"{"status":"working","message":"Fill route.","actions":[
            {"kind":"type","target":1,"text":"River"},
            {"kind":"type","target":2,"text":"Oak"},
            {"kind":"choose","target":3,"option":"4"},
            {"kind":"scroll","dy":300}]}"#;
        let (model, calls) = Replying::new(plan);
        let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let mut task = Task::new("Complete the route and scroll");
        task.mode = Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut obs = form(false);
        obs.page.as_mut().unwrap().nodes.push(PageNode {
            id: 3,
            role: "combobox".into(),
            name: "Day".into(),
            w: 40.,
            h: 12.,
            y: 42.,
            ..Default::default()
        });
        let first = agent.step(&id, obs.clone()).unwrap();
        assert_eq!(first.actions.len(), 3, "{:?}", first.dropped);
        assert!(
            first
                .actions
                .iter()
                .all(|a| a.target.is_some() && !a.check.is_empty()),
            "{:?}",
            first.actions
        );
        assert_eq!(crate::ledger::fills_of(&first.actions, 1).len(), 3);
        obs.results = first
            .actions
            .iter()
            .map(|a| ActionResult {
                id: a.id.clone(),
                ok: true,
                ..Default::default()
            })
            .collect();
        for (n, v) in obs
            .page
            .as_mut()
            .unwrap()
            .nodes
            .iter_mut()
            .zip(["River", "Oak", "4"])
        {
            n.value = v.into();
        }
        {
            let session = agent.session(&id).unwrap();
            let s = session.lock().unwrap();
            assert!(exact(&s, &obs, &s.verify), "{:?}", s.verify);
            let mut wrong = obs.clone();
            wrong.page.as_mut().unwrap().nodes[2].value = "1".into();
            assert!(!exact(&s, &wrong, &s.verify));
        }
        let before = states.lock().unwrap().len();
        let next = agent.step(&id, obs).unwrap();
        assert!(matches!(
            next.actions.first().map(|a| &a.kind),
            Some(Kind::Scroll { .. })
        ));
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert_eq!(states.lock().unwrap().len(), before);
    }
}
