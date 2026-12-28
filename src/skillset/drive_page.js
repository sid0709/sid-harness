// A page of Drive's, where the person's session is (`google_drive.rs`): one read of Drive's own service, asked as Drive's web
// app asks it, with the authorization Google's web apps make from the session's cookies (`SAPISIDHASH`, a hash of the cookie,
// the time and the page's origin). The platform runs it in a world of its own on a page it keeps out of sight
// (`Page::site_page`); the cookie is read here and hashed here, and only the service's answer leaves the page.
async (argument) => {
  if (location.hostname !== 'drive.google.com') {
    return { signedOut: `Google sent its page to ${location.hostname}, as it does with no login` };
  }
  const cookies = {};
  for (const part of document.cookie.split(/;\s*/)) {
    const at = part.indexOf('=');
    if (at > 0) cookies[part.slice(0, at)] = part.slice(at + 1);
  }
  const hash = async (secret) => {
    const now = Math.floor(Date.now() / 1000);
    const digest = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(`${now} ${secret} ${location.origin}`));
    return `${now}_${[...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, '0')).join('')}`;
  };
  const authorization = [];
  for (const [scheme, name] of [['SAPISIDHASH', 'SAPISID'], ['SAPISID1PHASH', '__Secure-1PAPISID'], ['SAPISID3PHASH', '__Secure-3PAPISID']]) {
    if (cookies[name]) authorization.push(`${scheme} ${await hash(cookies[name])}`);
  }
  if (!authorization.length) return { signedOut: 'Google keeps no login in Sid' };
  const response = await fetch(argument.url, {
    headers: { authorization: authorization.join(' '), 'x-goog-authuser': String(argument.uid) },
    credentials: 'include',
    cache: 'no-store',
  });
  return { status: response.status, text: await response.text() };
}
