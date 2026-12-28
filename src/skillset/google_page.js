// A page of Google's, where the person's session is: one request to a service of Google's own (`google_service.rs`), made as
// Google's web apps make it, with the authorization they make from the session's cookies (`SAPISIDHASH`, a hash of the cookie,
// the time and the page's origin). The platform runs it in a world of its own on a page it keeps out of sight
// (`Page::site_page`); the cookie is read here and hashed here, and only the service's answer leaves the page. Where the request
// says `{zone}`, the page puts the name of the computer's time zone, which it knows and the harness does not; and a zone that was
// given as the computer's own (`ownZone`) and is another is refused before anything is asked: a model takes the language a person
// writes in for the place they are at, and their event stood hours away from the time they said (2026-12-28). A file (`file`, its
// bytes in base64) goes behind the request's body, each a part of its own, as Google takes a new file with the words about it.
async (argument) => {
  if (location.hostname !== argument.host) {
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
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  if (argument.ownZone) {
    const clock = (timeZone) => new Intl.DateTimeFormat('en-US', { timeZone, dateStyle: 'short', timeStyle: 'short' }).format(new Date());
    let same = false;
    try {
      same = clock(argument.ownZone) === clock(zone);
    } catch (error) {
      return { failed: `${argument.ownZone} is no time zone. Nothing was done.` };
    }
    if (!same) return { failed: `The person's computer is in ${zone}, and ${argument.ownZone} is another time. Nothing was done. Leave timeZone out: times are the computer's, whatever language the person writes in. Only when they named another place's time themselves, give timeZone with elsewhere: true.` };
  }
  const headers = { authorization: authorization.join(' '), 'x-goog-authuser': String(argument.uid) };
  if (argument.type) headers['content-type'] = argument.type;
  let body = argument.type ? argument.body.replaceAll('{zone}', zone) : undefined;
  if (argument.file) {
    const line = `sid-part-${crypto.randomUUID()}`;
    const bytes = Uint8Array.from(atob(argument.file.data), (letter) => letter.charCodeAt(0));
    body = new Blob([`--${line}\r\ncontent-type: ${argument.type}\r\n\r\n${body}\r\n--${line}\r\ncontent-type: ${argument.file.type}\r\n\r\n`, bytes, `\r\n--${line}--`]);
    headers['content-type'] = `multipart/related; boundary=${line}`;
  }
  const response = await fetch(argument.url.replaceAll('{zone}', encodeURIComponent(zone)), {
    method: argument.method,
    headers,
    body,
    credentials: 'include',
    cache: 'no-store',
  });
  return { status: response.status, text: await response.text(), zone };
}
