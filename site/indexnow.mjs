// Tells Naver and Bing about the pages after a deploy. The key file is served by the eklab repo at the domain root.
const key = "4bd915b555fc442511e926b4084f03de";
const xml = await (await fetch("https://eklab.kr/software/mylight/sitemap.xml")).text();
const urlList = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1]);
const res = await fetch("https://api.indexnow.org/indexnow", {
  method: "POST",
  headers: { "content-type": "application/json; charset=utf-8" },
  body: JSON.stringify({ host: "eklab.kr", key, keyLocation: `https://eklab.kr/${key}.txt`, urlList }),
});
console.log(`IndexNow: ${urlList.length} pages, ${res.status}`);
