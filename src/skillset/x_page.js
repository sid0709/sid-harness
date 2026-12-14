// X's own page, where the person's session is (`x.rs`): one request of X's web API, made as X's web app makes it, with the
// session's CSRF token, which X keeps in a cookie its own scripts read (`ct0`) and sends back as a header. The platform runs it
// in a world of its own on a page of x.com it keeps out of sight (`Page::site_page`); the token is read here and used here, and
// only X's answer leaves the page.
async (argument) => {
  if (location.hostname !== 'x.com') {
    return { failed: `X's page went to ${location.hostname}: ask the person to sign in to X (x.com) in Sid.` };
  }
  const found = /(?:^|;\s*)ct0=([^;]+)/.exec(document.cookie);
  if (!found) return { failed: 'X is not signed in in Sid (no session): ask the person to sign in to X (x.com) in Sid.' };
  const token = decodeURIComponent(found[1]);
  const headers = {
    authorization: `Bearer ${argument.bearer}`,
    'x-csrf-token': token,
    'x-twitter-auth-type': 'OAuth2Session',
    'x-twitter-active-user': 'yes',
    'x-twitter-client-language': argument.lang || 'en',
  };
  if (argument.contentType) headers['content-type'] = argument.contentType;
  const init = { method: argument.method || 'GET', headers, credentials: 'include', cache: 'no-store' };
  if (argument.body) init.body = argument.body;
  const response = await fetch(argument.url, init);
  const text = await response.text();
  return { status: response.status, text: text.split(token).join('[token]') };
}
