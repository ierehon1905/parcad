// Which file each picture is served from: public/listing/<name>-<hash of its bytes>.png, so an address never changes what it shows.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const FILE = join(import.meta.dir, "addresses.json");
export const PUBLIC = join(import.meta.dir, "../../public/listing");
export const ADDRESS = "https://parcad.dev/listing/";

export const hashOf = (bytes: Uint8Array) => new Bun.CryptoHasher("sha256").update(bytes).digest("hex").slice(0, 8);

export const readAddresses = (): Record<string, string> => JSON.parse(readFileSync(FILE, "utf8"));

export function keep(name: string, bytes: Uint8Array): string {
  const file = `${name}-${hashOf(bytes)}.png`;
  writeFileSync(join(PUBLIC, file), bytes);
  writeFileSync(FILE, `${JSON.stringify({ ...readAddresses(), [name]: file }, null, 2)}\n`);
  return file;
}
