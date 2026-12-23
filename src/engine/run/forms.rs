//! Fast, bounded decisions for an ordinary form. Keep the original map for the
//! executor, checks, traces and rebinding. Condense only native option lists.
use super::*;
use crate::page::{PageMap, Written};

pub(super) fn ready(obs: &Observation, page: &PageMap) -> bool {
    if !obs
        .load
        .as_ref()
        .is_some_and(|l| l.drawn && l.idle && !l.stalled)
        || obs.results.iter().any(|r| !r.ok)
        || page.nodes.iter().any(|n| {
            matches!(
                n.role.as_str(),
                "alert" | "alertdialog" | "dialog" | "progressbar" | "status"
            ) || n
                .states
                .iter()
                .any(|s| matches!(s.as_str(), "busy" | "invalid"))
        })
    {
        return false;
    }
    let v = &obs.viewport;
    page.nodes
        .iter()
        .filter(|n| {
            n.role == "textbox"
                && !n.name.trim().is_empty()
                && !n.opaque
                && matches!(n.kind.as_str(), "text" | "email" | "url" | "tel")
                && n.w > 0.
                && n.h > 0.
                && n.x + n.w > v.scroll_x
                && n.y + n.h > v.scroll_y
                && n.x < v.scroll_x + v.width as f64
                && n.y < v.scroll_y + v.height as f64
                && !n
                    .states
                    .iter()
                    .any(|s| matches!(s.as_str(), "disabled" | "readonly" | "hidden"))
        })
        .take(2)
        .count()
        == 2
}

/// Whether the browser itself knows that the page has loaded: it was at rest when it was looked at (`PageLoad::at_rest`), and what
/// it shows is no splash screen and says of no part that it is still at work. Of 482 such questions in the runs of 2026-12-19 to 22,
/// 70 of the 75 about a map of three nodes or fewer were answered with yes; of the 407 about larger ones 66, nearly all of a page that
/// was still waiting for what its last click had asked for, which is not at rest.
pub(super) fn at_rest(obs: &Observation, page: &PageMap) -> bool {
    obs.load.as_ref().is_some_and(|load| load.at_rest && load.drawn && load.idle)
        && page.mapped() > 3
        && page.nodes.iter().all(|node| node.role != "progressbar" && node.states.iter().all(|state| state != "busy"))
}

// Only a status announcement and structural wrappers. A real page with
// controls, canvas content, errors or other text still gets the normal check.
pub(super) fn shell(page: &PageMap) -> bool {
    page.nodes
        .iter()
        .any(|n| matches!(n.role.as_str(), "status" | "progressbar"))
        && page.nodes.iter().all(|n| {
            matches!(n.role.as_str(), "status" | "progressbar")
                || (n.name.is_empty()
                    && matches!(n.role.as_str(), "application" | "main" | "document"))
        })
}

pub(super) fn view(page: &PageMap, obs: &Observation) -> Written {
    if !ready(obs, page) || !page.nodes.iter().any(|n| n.role == "option") {
        return page.written(&obs.viewport);
    }
    let mut compact = PageMap::default();
    let mut nodes = page.nodes.iter().peekable();
    while let Some(n) = nodes.next() {
        let mut node = n.clone();
        if n.role == "combobox" {
            // Native selects have zero-area child options. Keep all labels and
            // the selected option. Custom list rows keep their own click ids.
            let mut choices = Vec::new();
            while let Some(opt) = nodes.next_if(|o| {
                o.role == "option"
                    && o.frame == n.frame
                    && o.depth == n.depth + 1
                    && o.w == 0.
                    && o.h == 0.
                    && o.states.iter().all(|s| s == "selected")
            }) {
                choices.push(format!(
                    "{:?}{}",
                    opt.name,
                    if opt.states.is_empty() {
                        ""
                    } else {
                        " selected"
                    }
                ));
            }
            if !choices.is_empty() {
                node.states.push(format!("options=[{}]", choices.join(",")));
            }
        }
        compact.nodes.push(node);
    }
    compact.written(&obs.viewport).cut_from(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        observe::{PageLoad, Viewport},
        page::PageNode,
        testing::{Asked, Replying},
    };

    fn form() -> Observation {
        let mut nodes = Vec::new();
        for id in 1..=8 {
            let choice = id == 8;
            nodes.push(PageNode {
                id,
                role: if choice { "combobox" } else { "textbox" }.into(),
                kind: if choice { "" } else { "text" }.into(),
                name: format!("Field {id}"),
                w: 120.,
                h: 20.,
                x: 5.,
                y: id as f64 * 30.,
                ..Default::default()
            });
        }
        for id in 9..=68 {
            nodes.push(PageNode {
                id,
                role: "option".into(),
                name: format!("Region {id}"),
                depth: 1,
                states: if id == 9 {
                    vec!["selected".into()]
                } else {
                    vec![]
                },
                ..Default::default()
            });
        }
        Observation {
            url: "https://delivery.example/form".into(),
            viewport: Viewport {
                width: 800,
                height: 600,
                page_height: 600.,
                page_width: 800.,
                ..Default::default()
            },
            page: Some(PageMap { nodes }),
            load: Some(PageLoad {
                drawn: true,
                idle: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn native_labels_survive_compaction_but_custom_rows_and_errors_keep_full_context() {
        let obs = form();
        let mut page = obs.page.clone().unwrap();
        let full = page.text(&obs.viewport);
        let small = view(&page, &obs).text;
        assert!(small.len() < full.len(), "{small}");
        for n in &page.nodes {
            assert!(small.contains(&n.name));
        }
        assert!(small.contains("selected"));
        assert_eq!(page.nodes.len(), 68);
        page.nodes[9].w = 45.;
        // The options are on the page still, whether they are listed under their field or in its own line.
        let listed = page.written(&obs.viewport);
        assert!(!view(&page, &obs).since(&listed).unwrap_or_default().contains("gone"));
        assert!(view(&page, &obs).text.contains("option[10]"));
        page.nodes[0].states.push("invalid".into());
        assert!(!ready(&obs, &page));
        assert_eq!(view(&page, &obs).text, page.text(&obs.viewport));
        assert!(!shell(&page));
        eprintln!("form map {} -> {} bytes", full.len(), small.len());
    }

    #[test]
    fn four_status_looks_then_eight_fields_use_one_plan_and_no_loading_model() {
        use serde_json::json;
        let mut obs = form();
        let mut actions: Vec<_> = (1..8)
            .map(|id| json!({"kind":"type","target":id,"text":format!("Entry {id}")}))
            .collect();
        actions.push(json!({"kind":"choose","target":8,"option":"Region 42"}));
        actions.push(json!({"kind":"scroll","dy":300}));
        let (model, calls) = Replying::new(
            &json!({"status":"working","message":"Filling.","actions":actions}).to_string(),
        );
        let (decider, questions) = Asked::of(&[]);
        let agent = Agent::new(Config::default(), model).with_decider(decider);
        let mut task = Task::new("Fill the delivery form and scroll");
        task.mode = crate::task::Mode::Hybrid;
        let id = agent.start(task, Profile::default());
        let mut loading = obs.clone();
        loading.page = Some(PageMap {
            nodes: vec![PageNode {
                id: 1,
                role: "status".into(),
                name: "Loading…".into(),
                ..Default::default()
            }],
        });
        for _ in 0..4 {
            let step = agent.step(&id, loading.clone()).unwrap();
            assert!(matches!(step.actions[0].kind,Kind::Wait{ms} if ms<=250));
        }
        let first = agent.step(&id, obs.clone()).unwrap();
        assert_eq!(first.actions.len(), 8, "{:?}", first.dropped);
        for (n, a) in obs
            .page
            .as_mut()
            .unwrap()
            .nodes
            .iter_mut()
            .zip(first.actions)
        {
            n.value = match a.kind {
                Kind::Type { text, .. } => text,
                Kind::Choose { option, .. } => option,
                _ => panic!(),
            };
            obs.results.push(ActionResult {
                id: a.id,
                ok: true,
                ..Default::default()
            });
        }
        let next = agent.step(&id, obs).unwrap();
        assert!(matches!(next.actions[0].kind, Kind::Scroll { .. }));
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert!(questions.lock().unwrap().is_empty());
    }
}
