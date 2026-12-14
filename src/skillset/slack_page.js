// Slack's own page, where the person's session is (`slack.rs`): the workspaces Slack keeps in its storage, and a call of
// Slack's Web API made with a workspace's token as Slack's web app makes it. The platform runs it in a world of its own on a
// page of app.slack.com it keeps out of sight (`Page::site_page`); the token is read here and used here, and only the
// workspaces' names and the API's answers leave the page, with anything shaped like a token taken out of them.
async (argument) => {
  if (location.hostname !== 'app.slack.com') {
    return { failed: `Slack's page went to ${location.hostname}: ask the person to sign in to Slack (app.slack.com) in Sid.` };
  }
  let config = null;
  try {
    config = JSON.parse(localStorage.getItem('localConfig_v2') || 'null');
  } catch (error) {
    config = null;
  }
  const teams = config && config.teams ? Object.values(config.teams) : [];
  if (!teams.length) {
    return { failed: 'Slack is not signed in in Sid (it keeps no workspace): ask the person to sign in to Slack (app.slack.com) in Sid.' };
  }
  const scrub = (text) => String(text).replace(/xox[a-z]-[A-Za-z0-9%-]+/g, '[token]');
  const last = config.lastActiveTeamId || null;

  if (argument.op === 'workspaces') {
    return {
      lastActiveTeamId: last,
      workspaces: teams.map((team) => ({
        teamId: team.id,
        name: team.name || '',
        url: team.url || '',
        slug: team.domain || '',
        userId: team.user_id || null,
        iconUrl: (team.icon && (team.icon.image_88 || team.icon.image_68 || team.icon.image_44)) || '',
        status: team.token ? 'joined' : 'needs-login',
        isLastActive: team.id === last,
      })),
    };
  }

  if (argument.op === 'call') {
    const team = argument.teamId ? teams.find((known) => known.id === argument.teamId) : teams.find((known) => known.id === last) || teams[0];
    if (!team) return { failed: `No workspace ${argument.teamId} is signed in: list them with slack.listWorkspaces().` };
    if (!team.token) return { failed: `${team.name}: Slack wants the person to sign in to this workspace again.` };
    const form = new FormData();
    form.append('token', team.token);
    for (const [key, value] of Object.entries(argument.args || {})) {
      if (value === undefined || value === null) continue;
      form.append(key, typeof value === 'string' ? value : JSON.stringify(value));
    }
    const base = (team.url || 'https://slack.com/').replace(/\/?$/, '/');
    const response = await fetch(`${base}api/${argument.method}`, { method: 'POST', body: form, credentials: 'include' });
    return { status: response.status, text: scrub(await response.text()) };
  }

  return { failed: `slack has no ${argument.op}.` };
}
