use super::*;

/// The JSON schema the reply must fit. A provider's strict mode needs every property of an
/// object present, so an action is one of several shapes, each with only the fields its kind
/// uses: a click is not twelve fields with nine of them null. The order of the properties is the
/// order the model writes them in: the observation first, so it reads the screen before it
/// decides, and the actions last.
/// With `dom`, a pointed action names a node by number (`target`) instead of a point, scroll
/// goes to a height or a node, and `read` exists. With `points` too (hybrid mode), a pointed
/// action may name a point of the screen instead, for what the map has no node for.
/// With a vault that has details to type by reference, `type` also has a `vault`; with answers
/// to recall, there is a `recall` action.
pub fn reply_schema(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault) -> Value {
    reply_schema_for(survey, checks, dom, points, vault, false)
}

/// [`reply_schema`] for a run that may have tabs (`Task::tabs`): `switch_tab`, `new_tab`, `close_tab` and
/// `park_tab` exist too. The same for the whole run, so that the prompt the provider caches does not change in
/// the middle of it.
pub fn reply_schema_for(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool) -> Value {
    reply_schema_with(survey, checks, dom, points, vault, tabs, false)
}

/// [`reply_schema_for`] for a task that goes in milestones (`Task::milestones`), which has a `milestone` too. Fixed for
/// the whole run like the rest.
pub fn reply_schema_with(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool, milestones: bool) -> Value {
    reply_schema_full(survey, checks, dom, points, vault, tabs, milestones, false)
}

/// [`reply_schema_with`] for a task that has skills (`Task::skills`), which has a `skill` action too. Fixed for the whole run like
/// the rest.
#[allow(clippy::too_many_arguments)]
pub fn reply_schema_full(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool, milestones: bool, skills: bool) -> Value {
    reply_schema_with_browser(survey, checks, dom, points, vault, tabs, milestones, skills, crate::task::BrowserActions::default())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn reply_schema_with_browser(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool, milestones: bool, skills: bool, browser: crate::task::BrowserActions) -> Value {
    // DOM mode plans from the map: no survey, no screens, no settled parts, no field list.
    let survey = survey && !dom;
    let string = json!({"type": "string"});
    let null_string = or_null(json!({"type": "string"}));
    let number = json!({"type": "number"});
    let null_number = or_null(json!({"type": "number"}));
    let integer = json!({"type": "integer"});
    let null_integer = or_null(json!({"type": "integer"}));
    let point = |kinds: &[&str], extra: Vec<(&str, Value)>| -> Value {
        let mut fields = vec![("kind", kind_enum(kinds))];
        if survey {
            fields.push(("screen", null_integer.clone()));
        }
        if dom && points {
            fields.push(("target", null_integer.clone()));
            fields.push(("x", null_number.clone()));
            fields.push(("y", null_number.clone()));
        } else if dom {
            fields.push(("target", integer.clone()));
        } else {
            fields.push(("x", number.clone()));
            fields.push(("y", number.clone()));
        }
        fields.push(("label", null_string.clone()));
        fields.extend(extra);
        if checks {
            fields.push(("check", null_string.clone()));
        }
        object(fields)
    };
    let plain = |kind: &str, extra: Vec<(&str, Value)>| -> Value {
        let mut fields = vec![("kind", kind_enum(&[kind]))];
        if dom && matches!(kind, "type" | "choose") {
            fields.push(("target", null_integer.clone()));
        }
        fields.extend(extra);
        if checks {
            fields.push(("check", null_string.clone()));
        }
        object(fields)
    };
    let held = or_null(json!({"type": "string", "enum": ["Shift", "Control", "Alt", "Meta", "Shift+Meta", "Shift+Control", "Shift+Alt"]}));
    let mut drag = vec![("kind", kind_enum(&["drag"]))];
    if survey {
        drag.push(("screen", null_integer.clone()));
    }
    drag.push(("path", json!({"type": "array", "items": object(vec![("x", number.clone()), ("y", number.clone())])})));
    drag.push(("label", null_string.clone()));
    drag.push(("modifiers", held.clone()));
    if checks {
        drag.push(("check", null_string.clone()));
    }
    let mut shapes = vec![
        point(&["click", "double_click", "triple_click", "right_click", "hover"], {
            let mut extra = vec![
                ("commit", or_null(json!({"type": "string", "enum": ["next", "send", "pay", "post", "delete", "create_account", "attest"]}))),
                ("modifiers", held),
            ];
            // A control named by its label alone says which part of the page it is in.
            if dom && points {
                extra.push(("in", null_string.clone()));
            }
            extra
        }),
        object(drag),
        point(&["upload"], vec![("resource", null_string.clone())]),
        plain("type", {
            let mut fields = vec![("text", string.clone()), ("secret", or_null(json!({"type": "boolean"})))];
            if vault.has_references() {
                fields.push(("vault", null_string.clone()));
            }
            fields
        }),
        plain("key", vec![("keys", string.clone())]),
        if dom && points {
            // A point too, for a part of the page the map has no node for (a list drawn beside a map).
            plain("scroll", vec![("to", null_number.clone()), ("target", null_integer.clone()), ("x", null_number.clone()), ("y", null_number.clone()), ("dx", null_number.clone()), ("dy", null_number.clone())])
        } else if dom {
            plain("scroll", vec![("to", null_number.clone()), ("target", null_integer.clone()), ("dx", null_number.clone()), ("dy", null_number.clone())])
        } else {
            plain("scroll", vec![("x", null_number.clone()), ("y", null_number.clone()), ("dx", number.clone()), ("dy", number.clone())])
        },
        object(vec![("kind", kind_enum(&["wait"])), ("ms", json!({"type": "integer"}))]),
        plain("navigate", vec![("url", string.clone())]),
        plain("choose", vec![("option", string.clone())]),
        plain("back", vec![]),
        object(vec![("kind", kind_enum(&["resume"]))]),
        // Whatever the mode: a search's result and a document's text are words, not a map.
        plain("search", vec![("query", string.clone())]),
    ];
    if dom {
        shapes.insert(0, fill(points, vault.has_references()));
    }
    if browser.read_document {
        shapes.push(plain("read_document", vec![("url", string.clone())]));
    }
    if browser.files {
        let target = |mut fields: Vec<(&'static str, Value)>| {
            if dom {
                fields.insert(0, ("target", null_integer.clone()));
            }
            fields
        };
        shapes.push(plain("capture", target(vec![("name", null_string.clone()), ("whole", or_null(json!({"type": "boolean"})))])));
        shapes.push(plain("download", target(vec![("url", null_string.clone())])));
    }
    if browser.chrome {
        shapes.push(plain("forward", vec![]));
        shapes.push(plain("reload", vec![("hard", or_null(json!({"type": "boolean"})))]));
        shapes.push(plain("stop", vec![]));
        shapes.push(plain("find", vec![("text", string.clone()), ("next", or_null(json!({"type": "boolean"})))]));
    }
    if browser.session {
        // A script that only calls skills' functions needs no origin of its own.
        shapes.push(plain("eval", vec![("origin", null_string.clone()), ("source", string.clone())]));
    }
    if survey {
        shapes.push(object(vec![("kind", kind_enum(&["survey"]))]));
    }
    if vault.has_answers() {
        shapes.push(plain("recall", vec![("key", string.clone())]));
    }
    // Only when the run can read the person's mail, which is so from its start (`vault::MAIL_CODE_KEY`).
    if vault.field(crate::vault::MAIL_CODE_KEY).is_some() {
        shapes.push(plain("mail_code", vec![("want", json!({"type": "string", "enum": ["code", "link"]}))]));
    }
    // Only a run that was given skills (`Task::skills`), which is so from its start.
    if skills {
        shapes.push(plain("skill", vec![("name", string.clone())]));
        // A picture the CAPTCHA model reads: its answer comes with the next look.
        let mut fields = vec![("kind", kind_enum(&["captcha"])), ("target", null_integer.clone()), ("question", null_string.clone())];
        if survey {
            fields.insert(1, ("screen", null_integer.clone()));
        }
        shapes.push(object(fields));
    }
    if dom {
        shapes.push(plain("read", vec![("target", integer.clone())]));
        if browser.paste {
            shapes.push(plain("paste", vec![("target", null_integer.clone()), ("text", null_string.clone()), ("replace", or_null(json!({"type": "boolean"}))), ("table", or_null(json!({"type": "array", "items": {"type": "array", "items": {"type": "string"}}}))), ("find", null_string.clone())]));
        }
    }
    if browser.read_pages && (dom || browser.session) {
        shapes.push(plain("read_pages", vec![
            ("urls", json!({"type":"array","items":{"type":"string"}})),
            ("extract", or_null(json!({"type":"array","items":{"type":"string"}}))),
        ]));
    }
    if tabs {
        // The number is the one the list of tabs gives; a close without one closes the tab the run is in.
        shapes.push(plain("switch_tab", vec![("tab", integer.clone())]));
        shapes.push(plain("new_tab", vec![("url", string.clone()), ("background", or_null(json!({"type": "boolean"})))]));
        shapes.push(plain("close_tab", vec![("tab", null_integer.clone())]));
        shapes.push(plain("park_tab", vec![("tab", integer.clone())]));
    }
    let stop = or_null(object(vec![
        ("reason", json!({"type": "string", "enum": ["captcha", "verification_code", "verification_link", "identity", "payment", "credentials", "account_rejected", "unavailable", "decision", "missing_detail", "page_problem", "other"]})),
        ("problem", string.clone()),
        ("action", string.clone()),
    ]));
    let mut fields = vec![
        ("observation", string.clone()),
        ("memo", null_string.clone()),
        ("status", json!({"type": "string", "enum": ["working", "done", "need_person", "stuck"]})),
        ("message", string.clone()),
        ("proof", null_string.clone()),
        ("answer", null_string.clone()),
        ("source", or_null(json!({"type": "array", "items": object(vec![("node", null_integer.clone()), ("text", string.clone())])}))),
        ("learned", or_null(json!({"type": "array", "items": {"type": "string"}}))),
        ("stop", stop),
        (
            "question",
            or_null(object(vec![
                ("text", string.clone()),
                ("why", null_string.clone()),
                ("about", null_string.clone()),
                (
                    "options",
                    or_null(json!({"type": "array", "items": object(vec![
                        ("label", string.clone()),
                        ("detail", null_string.clone()),
                        ("recommended", or_null(json!({"type": "boolean"}))),
                    ])})),
                ),
                ("private", or_null(json!({"type": "boolean"}))),
            ])),
        ),
        ("assumed", or_null(json!({"type": "array", "items": {"type": "string"}}))),
    ];
    if milestones {
        fields.push(("milestone", or_null(object(vec![("status", json!({"type": "string", "enum": ["done", "failed"]})), ("result", string.clone())]))));
    }
    if survey {
        // The screens the model will not come back to: asked last of the notes, before the plan.
        fields.push(("settled", or_null(json!({"type": "array", "items": {"type": "integer"}}))));
        // Every question of the form as the model reads it, with its state: the run's to-do list.
        let field = object(vec![
            ("label", string.clone()),
            ("screen", json!({"type": "integer"})),
            ("y", number.clone()),
            ("state", json!({"type": "string", "enum": ["filled", "empty", "optional", "needs_person"]})),
        ]);
        fields.push(("fields", or_null(json!({"type": "array", "items": field}))));
    }
    if vault.has_readable_memory() {
        fields.push(("memoryUses", crate::resource::MemoryUse::schema()));
    }
    fields.push(("actions", json!({"type": "array", "items": {"anyOf": shapes}})));
    object(fields)
}

/// The shape of a `fill`: a list of controls, each with what it is to hold. An entry too is one of several shapes, so that the many
/// plain ones of a long form are written with two fields and no nulls. Each shape begins with a field of its own, since OpenAI's
/// strict mode refuses shapes that begin alike. The browser proves what it filled: there is no check.
fn fill(points: bool, vault: bool) -> Value {
    let string = || json!({"type": "string"});
    let target = || ("target", json!({"type": "integer"}));
    let value = || ("value", json!({"anyOf": [string(), {"type": "boolean"}, {"type": "array", "items": string()}]}));
    let mut entries = vec![
        object(vec![target(), value()]),
        object(vec![("secret", json!({"type": "boolean"})), target(), ("value", string())]),
        object(vec![("commit", kind_enum(&["attest"])), target(), value()]),
    ];
    if vault {
        entries.push(object(vec![("vault", string()), target()]));
    }
    // A control an earlier answer of the same form brings has no number yet.
    if points {
        entries.push(object(vec![("label", string()), ("in", or_null(string())), value()]));
    }
    object(vec![("kind", kind_enum(&["fill"])), ("entries", json!({"type": "array", "items": {"anyOf": entries}}))])
}

/// A field that may be null, written as `anyOf` with null: the one form every provider's strict mode takes. A list of
/// types (`"type": ["string", "null"]`) is not: Anthropic checks an `enum` against the whole list as one type and
/// refuses the schema ("Enum value 'all' does not match declared type '['string', 'null']'"), so no field is written
/// that way (`every_reply_schema_is_one_every_provider_takes`).
fn or_null(schema: Value) -> Value {
    json!({"anyOf": [{"type": "null"}, schema]})
}

/// A strict object schema over fields, in order.
fn object(fields: Vec<(&str, Value)>) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, schema) in fields {
        required.push(Value::String(name.to_string()));
        properties.insert(name.to_string(), schema);
    }
    json!({"type": "object", "additionalProperties": false, "required": required, "properties": properties})
}

fn kind_enum(kinds: &[&str]) -> Value {
    json!({"type": "string", "enum": kinds})
}
