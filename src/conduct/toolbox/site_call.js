// One request a run makes of the site of the page in view, from that page, as the page's own scripts make theirs: the browser
// sends the profile's session with it, and only the status and the text of the answer come back. A request to another site is
// refused here, whatever address it names. Built by `automation.rs` (`PageRequest::SiteCall`), with the headers of a request the
// page made itself when the run asked for one `like` it.
async (spec) => {
    let target;
    try {
        target = new URL(spec.url, location.href);
    } catch {
        return {failed: "That is not an address a request can go to."};
    }
    if (target.origin !== location.origin) {
        return {otherSite: location.origin};
    }
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), spec.timeoutMs);
    try {
        const init = {
            method: spec.method,
            credentials: 'same-origin',
            cache: 'no-store',
            headers: spec.headers || {},
            signal: controller.signal,
        };
        if (!['GET', 'HEAD'].includes(spec.method) && typeof spec.body === 'string') {
            init.body = spec.body;
        }
        const response = await fetch(target.href, init);
        const text = await response.text();
        return {
            status: response.status,
            ok: response.ok,
            type: response.headers.get('content-type') || '',
            text: text.slice(0, spec.limit),
            cut: text.length > spec.limit,
        };
    } catch (error) {
        return {failed: String((error && error.message) || error)};
    } finally {
        clearTimeout(timer);
    }
}
