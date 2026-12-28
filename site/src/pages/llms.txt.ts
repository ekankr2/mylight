import { groups } from "../parts";
import { DOWNLOAD, en, ko, REPO, sentences, SITE } from "../text";

const list = (kind: "board" | "card") =>
  groups.filter((g) => g.kind === kind).map((g) => `- ${g.en} (${g.ko}): ${g.chip ? en.anyWith(g.chip) : `${g.names.length} models`}`).join("\n");
const faq = (t: typeof ko) => t.faq.map(([q, a]) => `### ${q}\n${sentences(a)}`).join("\n\n");

export const GET = () =>
  new Response(`# MyLight

> ${en.description}

- Download: ${DOWNLOAD}
- Source code (GPL-2.0): ${REPO}
- Pages: ${SITE}/ (Korean), ${SITE}/en/ (English), ${SITE}/zh/ (Chinese)
- Tested on real parts: Gigabyte B850M AORUS ELITE WIFI6E ICE, ZOTAC RTX 5070 SOLID. Everything else is experimental.

## Motherboards
${list("board")}

## NVIDIA graphics cards
${list("card")}

## Not supported
${en.not}

## Questions
${faq(en)}

## 자주 묻는 질문
${faq(ko)}
`, { headers: { "content-type": "text/plain; charset=utf-8" } });
