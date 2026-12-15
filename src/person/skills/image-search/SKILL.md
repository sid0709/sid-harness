---
name: image-search
description: Read this when you need to find pictures: search Google Images with no tab and get each picture's address, size, page and site.
keywords: image search, images, photo search, google images, thumbnail, picture, 이미지 검색
---
Use `imageSearch.search` in an eval (no origin needed). It reads Google Images' results with the browser's own session and gives compact JSON; no tab and no page map.

```js
const results = await imageSearch.search("max verstappen", { limit: 10 });
// [{title, sourceName, pageUrl, imageUrl, thumbnailUrl, width, height, dominantColor, licensable?}]
const large = await imageSearch.search("red panda", { size: "large", color: "red", type: "clipart", license: "creativeCommons", time: "year", safeSearch: "active" });
return results.slice(0, 5);
```

- Options: limit (20), size large | medium | icon, color (black, blue, brown, gray, green, orange, pink, purple, red, teal, white, yellow, transparent), type animated | clipart | lineart, license creativeCommons | commercial, time day | week | month | year, safeSearch active | off.
- imageUrl is the picture itself when Google gives it, thumbnailUrl Google's small copy. pageUrl is where the picture is shown: open it to check the context or who made it.
- A license filter is Google's hint, not a permission: say so when the person means to reuse a picture.
- When it fails (Google asks for a check, or the page changed), open https://www.google.com/search?udm=2&q=<words> in a tab and read the results there.
