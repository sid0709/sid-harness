//! The tools of the servers a run is given, a server at a time: the line the router reads of each
//! server, and, when there are more tools than a prompt holds well, those of the servers the request
//! names.

use crate::{resource::ResourceKind, tools::Tool};

/// More tools of servers than this, and a run is given those of the servers its request names.
const BUDGET: usize = 40;
/// The tools named in a server's line.
const NAMED: usize = 6;

/// The server a server's tool belongs to (`mcp-<server>-<index>`), and the server's name (the
/// tool's title is `<name> · <tool>`).
fn server_of(tool: &Tool) -> Option<(&str, &str)> {
    if tool.kind != ResourceKind::Mcp {
        return None;
    }
    let (server, _) = tool.id.strip_prefix("mcp-")?.rsplit_once('-')?;
    Some((server, tool.title.split(" · ").next().unwrap_or(&tool.title)))
}

/// A line for each server, for the router: its name, the names of its tools, and `asks_first`.
pub fn lines(tools: &[Tool], asks_first: &str) -> Vec<String> {
    let mut servers: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    for tool in tools {
        let Some((server, name)) = server_of(tool) else { continue };
        let tool_name = tool.title.split_once(" · ").map_or(tool.title.as_str(), |(_, tool)| tool);
        match servers.iter_mut().find(|(id, _, _)| *id == server) {
            Some((_, _, names)) => names.push(tool_name),
            None => servers.push((server, name, vec![tool_name])),
        }
    }
    servers
        .into_iter()
        .map(|(_, name, tools)| {
            let more = tools.len().saturating_sub(NAMED);
            let tail = if more > 0 { format!(" and {more} more") } else { String::new() };
            format!("{name} ({}{tail}) {asks_first}", tools[..tools.len().min(NAMED)].join(", "))
        })
        .collect()
}

/// When the servers' tools are more than a prompt holds well, keeps only those of the servers the
/// request names; all of them when it names none, as before.
pub fn narrow(tools: &mut Vec<Tool>, request: &str) {
    if tools.iter().filter(|tool| server_of(tool).is_some()).count() <= BUDGET {
        return;
    }
    let request = request.to_lowercase();
    let named: Vec<String> = tools
        .iter()
        .filter_map(server_of)
        .filter(|(_, name)| names(&request, name))
        .map(|(server, _)| server.to_owned())
        .collect();
    if named.is_empty() {
        return;
    }
    tools.retain(|tool| server_of(tool).is_none_or(|(server, _)| named.iter().any(|kept| kept == server)));
}

/// Whether a request (in lower case) names a server: its whole name, or a word of its name of four
/// letters or more, as a word of the request.
fn names(request: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    let split = |text: &str| -> Vec<String> { text.split(|c: char| !c.is_alphanumeric() && c != '.').map(|word| word.trim_matches('.').to_owned()).filter(|word| !word.is_empty()).collect() };
    let words = split(request);
    request.contains(&name) || split(&name).into_iter().filter(|part| part.chars().count() >= 4).any(|part| words.contains(&part))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(server: &str, index: usize, name: &str, tool: &str) -> Tool {
        Tool { id: format!("mcp-{server}-{index}"), title: format!("{name} · {tool}"), description: String::new(), kind: ResourceKind::Mcp, reaches: Vec::new() }
    }

    fn many() -> Vec<Tool> {
        let mut tools: Vec<Tool> = (0..30).map(|i| tool("s1", i, "Issue Tracker", &format!("t{i}"))).collect();
        tools.extend((0..30).map(|i| tool("s2", i, "Design Board", &format!("d{i}"))));
        tools.push(Tool { id: "get-current-time".into(), title: "Current time".into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() });
        tools
    }

    #[test]
    fn the_router_reads_a_line_for_each_server() {
        let lines = lines(&many(), "(asked first)");
        assert_eq!(lines, ["Issue Tracker (t0, t1, t2, t3, t4, t5 and 24 more) (asked first)", "Design Board (d0, d1, d2, d3, d4, d5 and 24 more) (asked first)"]);
        assert_eq!(super::lines(&[tool("7", 0, "Notes", "search")], "(asked first)"), ["Notes (search) (asked first)"]);
    }

    #[test]
    fn too_many_tools_keep_those_of_the_servers_the_request_names_and_none_named_keeps_all() {
        let mut tools = many();
        narrow(&mut tools, "Open an issue in the Tracker for the login bug");
        assert_eq!(tools.len(), 31, "the tracker's thirty and the clock");
        assert!(tools.iter().all(|tool| !tool.id.starts_with("mcp-s2-")));
        let mut tools = many();
        narrow(&mut tools, "make the login page nicer");
        assert_eq!(tools.len(), 61, "none named: all stay");
        let mut few: Vec<Tool> = (0..5).map(|i| tool("s1", i, "Issue Tracker", "t")).collect();
        narrow(&mut few, "design something");
        assert_eq!(few.len(), 5, "a few tools are all given");
    }
}
