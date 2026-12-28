// Google's results page in a page out of sight, for when Google gives a request alone no results (`google_search.rs`): the part of
// it that holds them, without what no reader needs. A page that asks for a human check is said to be one, and left as it is.
async () => {
  const until = Date.now() + 15000;
  const there = () => document.querySelector('#rso a h3, [data-news-doc-id], #captcha-form, form[action*="consent"]') || /did not match any/.test(document.body.innerText);
  while (!there() && Date.now() < until) await new Promise((done) => setTimeout(done, 150));
  if (document.querySelector('#captcha-form') || location.pathname.startsWith('/sorry')) return { check: true };
  if (location.hostname !== 'www.google.com') return { elsewhere: location.hostname };
  const part = (document.querySelector('#rcnt') || document.body).cloneNode(true);
  part.querySelectorAll('script, style, svg, img, noscript').forEach((one) => one.remove());
  return { html: part.outerHTML.slice(0, 900000) };
}
