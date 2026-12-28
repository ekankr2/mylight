// 앱 소스의 지원 목록을 그대로 읽는다. 앱에 부품을 추가하면 다음 빌드에 같이 반영된다.
import { readFileSync } from "node:fs";
import msi from "./msi-boards.json";

const rs = (f: string) => readFileSync(`../src/${f}`, "utf8");

export const VERSION = rs("../Cargo.toml").match(/^version = "(.+)"/m)![1];

const boards = [...rs("board_table.rs").matchAll(/boards: &\[([^\]]*)\]/g)].flatMap((m) => [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]));
const cards = [...rs("gpu_table.rs").matchAll(/\(0x\w+, 0x(\w+), 0x\w+, 0x\w+, "([^"]+)"\)/g)].map((m) => ({ vendor: m[1], name: m[2] }));

const TESTED = ["B850M AORUS ELITE WIFI6E ICE", "ZOTAC RTX 5070 SOLID"];

export type Group = { ko: string; en: string; zh: string; alias: string; kind: "board" | "card"; names: string[]; chip?: string };

const ZH: Record<string, string> = { Gigabyte: "技嘉", MSI: "微星", ASUS: "华硕", ASRock: "华擎", ZOTAC: "索泰", Palit: "同德", Gainward: "耕升", Colorful: "七彩虹" };

const uniq = (v: string[]) => [...new Set(v)].sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
const card = (vendor: string, ko: string, en: string, alias = ""): Group => ({
  ko, en, zh: ZH[en] ?? en, alias: `${ko} ${en} ${ZH[en] ?? ""} ${alias}`, kind: "card",
  names: uniq(cards.filter((c) => c.vendor === vendor).map((c) => c.name)),
});

export const groups: Group[] = [
  { ko: "기가바이트", en: "Gigabyte", zh: "技嘉", alias: "技嘉 기가바이트 gigabyte 어로스 aorus", kind: "board", names: uniq(boards) },
  { ko: "MSI", en: "MSI", zh: "微星", alias: "微星 msi 엠에스아이", kind: "board", names: uniq(Object.values(msi)) },
  { ko: "에이수스", en: "ASUS", zh: "华硕", alias: "", kind: "board", names: [], chip: "Aura USB" },
  { ko: "애즈락", en: "ASRock", zh: "华擎", alias: "", kind: "board", names: [], chip: "Polychrome USB" },
  card("1043", "에이수스", "ASUS", "아수스"),
  card("1462", "MSI", "MSI", "엠에스아이"),
  card("1458", "기가바이트", "Gigabyte", "어로스"),
  card("19DA", "조텍", "ZOTAC"),
  card("1569", "팔릿", "Palit"),
  card("10B0", "게인워드", "Gainward"),
  card("7377", "컬러풀", "Colorful", "아이게임"),
  card("196E", "PNY", "PNY", "피엔와이"),
];

export const isTested = (n: string) => TESTED.includes(n);
export const count = (kind: Group["kind"]) => groups.filter((g) => g.kind === kind).reduce((a, g) => a + g.names.length, 0);
