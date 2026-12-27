// Check every card's pictures and print what goes in its form:
//
//     bun pictures/listing/card.ts [claude]
//
// `bun run build` runs it too, so a card never names a picture the site does not serve.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { ADDRESS, hashOf, PUBLIC, readAddresses } from "./addresses";
import { CARDS, PICTURES } from "./pictures";

const PNG = "89504e470d0a1a0a";
const addresses = readAddresses();
const wrong: string[] = [];
const only = process.argv[2];
if (only && !CARDS[only]) throw new Error(`no card "${only}": ${Object.keys(CARDS).join(", ")}`);

for (const file of readdirSync(PUBLIC)) {
  const bytes = readFileSync(join(PUBLIC, file));
  if (!file.endsWith(`-${hashOf(bytes)}.png`)) wrong.push(`${file} is not what its name says: a changed picture goes in under a new name, which shoot.ts gives it`);
}

for (const [card, { form, least, most, leastWidth, pictures }] of Object.entries(CARDS)) {
  if (pictures.length < least || pictures.length > most) wrong.push(`${card} takes ${least} to ${most} pictures and has ${pictures.length}`);
  const lines = pictures.map((name) => {
    const picture = PICTURES.find((p) => p.name === name);
    const file = addresses[name];
    if (!picture || !file || !existsSync(join(PUBLIC, file))) {
      wrong.push(`${card} shows "${name}", which has no picture: bun pictures/listing/shoot.ts ${name}`);
      return "";
    }
    const bytes = readFileSync(join(PUBLIC, file));
    const width = bytes.subarray(0, 8).toString("hex") === PNG ? bytes.readUInt32BE(16) : 0;
    if (width < leastWidth) wrong.push(`${file} is ${width} px wide, and ${card} takes a PNG of ${leastWidth} or more`);
    return `${ADDRESS}${file}\n${picture.prompt}\n`;
  });
  if (only === card) console.log(`${form}\n\n${lines.join("\n")}`);
}

if (wrong.length) {
  console.error(wrong.join("\n"));
  process.exit(1);
}
const onCards = new Set(Object.values(CARDS).flatMap((card) => card.pictures.map((name) => addresses[name])));
const older = readdirSync(PUBLIC).filter((file) => !onCards.has(file));
console.log(`pictures on the cards: ${onCards.size}${older.length ? `; kept for cards already published: ${older.join(", ")}` : ""}`);
