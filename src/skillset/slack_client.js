// The Slack skill's client (`slack.rs`): `await slack.getClient(teamId)` gives an object on which any method of Slack's Web
// API is called by its name, as with Slack's own SDK (`client.conversations.history({channel, limit})`, `client.chat.postMessage
// ({channel, text})`, `client.apiCall("users.info", {user})`). Each call goes through `slack.__call`.
(() => {
  const client = (teamId) => {
    const method = (name) => new Proxy(function () {}, {
      get(_, part) {
        if (typeof part !== 'string' || part === 'then') return undefined;
        return method(`${name}.${part}`);
      },
      apply(_, __, args) {
        return slack.__call(teamId, name, args[0] || {});
      },
    });
    return new Proxy({}, {
      get(_, part) {
        if (typeof part !== 'string' || part === 'then') return undefined;
        if (part === 'teamId') return teamId;
        if (part === 'apiCall') return (name, args) => slack.__call(teamId, name, args || {});
        return method(part);
      },
    });
  };
  slack.getClient = async (teamId) => {
    const listed = await slack.listWorkspaces();
    const id = teamId || listed.lastActiveTeamId || (listed.workspaces[0] || {}).teamId;
    const workspace = listed.workspaces.find((known) => known.teamId === id);
    if (!workspace) throw new Error(`No workspace ${teamId} is signed in; these are: ${listed.workspaces.map((known) => `${known.name} (${known.teamId})`).join(', ')}`);
    if (workspace.status !== 'joined') throw new Error(`${workspace.name}: Slack wants the person to sign in to this workspace again.`);
    return client(id);
  };
  // Nothing is kept between calls: the workspaces are read afresh each time.
  slack.invalidateCache = async () => undefined;
})();
