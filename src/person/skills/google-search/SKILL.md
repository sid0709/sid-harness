---
name: google-search
description: For Google's own results or news with its filters (past week, a country, one site), when the search action is not enough.
keywords: google search, serp, search operators, news search, site:, exact phrase
called: search google, google for, google news, on google
---
When the person asks for a search of Google, for news, or for results of a time, a country, a site or an exact phrase: `googleSearch.search` in an eval (no origin needed), then read_pages for the pages that hold the answer. No tab opens. The search action and a click on a result open pages in the tab: they are for when the person wants to see them, or a page has to be worked with.

```js
return await googleSearch.search("red panda census", { past: "month", site: "zoo.org" });
// {count, results: [{title, url, site, snippet, date?}], page, hasMore}
return await googleSearch.search("red panda", { news: true, past: "week", country: "us" });   // the news, each with its time
return await googleSearch.search("weather in Chicago", { answer: true });                      // and `answer`: what Google's page says above its results
```

- Options: past hour | day | week | month | year, news true, exact true, site, after and before ("2026-01-31"), country ("us") and language ("de"), page (2 for the next ten), limit, answer true. Operators work in the words too: "an exact phrase", filetype:pdf, -word, intitle:, inurl:, OR.
- One search at a time, and read its results before you word the next: a burst brings a human check. When the function says that Google asks for one, search no more with it.
- A snippet is never the answer: open or read the page that holds it (read_pages, all the ones you need in one step) and quote its lines. Prefer results from the organisation the question is about. `answer` is Google's own summary: good for the weather, a score or a conversion, a lead for anything else.
- When the function fails, open https://www.google.com/search?q=<words> in a tab and read the results there. Choose "Reject all" when a consent notice comes first.
