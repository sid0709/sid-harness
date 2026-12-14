// A Google page where the person's session is (`google_people.rs`): Google's people lookup, asked as Google's own web apps ask
// it, with the authorization they make from the session's cookies (`SAPISIDHASH`, a hash of the cookie, the time and the
// page's origin). The platform runs it in a world of its own on a Google page it keeps out of sight (`Page::site_page`); the
// cookie is read here and hashed here, and only who the addresses belong to leaves the page.
async (argument) => {
  if (location.hostname !== 'photos.google.com') {
    return { failed: `Google's page went to ${location.hostname}: ask the person to sign in to Google in Sid.` };
  }
  const cookies = {};
  for (const part of document.cookie.split(/;\s*/)) {
    const at = part.indexOf('=');
    if (at > 0) cookies[part.slice(0, at)] = part.slice(at + 1);
  }
  const sapisid = cookies.SAPISID || cookies['__Secure-3PAPISID'];
  if (!sapisid) return { failed: 'Google is not signed in in Sid: ask the person to sign in to Google in Sid.' };
  const hash = async (secret) => {
    const now = Math.floor(Date.now() / 1000);
    const digest = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(`${now} ${secret} ${location.origin}`));
    return `${now}_${[...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, '0')).join('')}`;
  };
  let authorization = `SAPISIDHASH ${await hash(sapisid)}`;
  if (cookies['__Secure-1PAPISID']) authorization += ` SAPISID1PHASH ${await hash(cookies['__Secure-1PAPISID'])}`;
  if (cookies['__Secure-3PAPISID']) authorization += ` SAPISID3PHASH ${await hash(cookies['__Secure-3PAPISID'])}`;
  const results = [];
  for (const email of argument.emails) {
    const query = new URLSearchParams({ id: email, type: 'EMAIL', matchType: 'EXACT', 'core_id_params.enable_private_names': 'true' });
    for (const path of ['person.name', 'person.photo', 'person.email', 'person.metadata']) query.append('requestMask.includeField.paths', path);
    for (const container of ['PROFILE', 'DOMAIN_PROFILE', 'CONTACT', 'DOMAIN_CONTACT', 'AFFINITY']) query.append('request_mask.include_container', container);
    const response = await fetch(`https://people-pa.clients6.google.com/v2/people/lookup?${query}`, {
      headers: { authorization, 'x-goog-api-key': argument.key, 'x-goog-authuser': String(argument.uid) },
      credentials: 'include',
      cache: 'no-store',
    });
    results.push({ email, status: response.status, text: await response.text() });
  }
  return { results };
}
