/**
 * Copy `text` once it comes, and say whether it was copied.
 *
 * Safari lets a page copy only inside the press itself, so the promise is
 * handed over there, before anything is waited for: call this first in the
 * handler, with the request already on its way.
 */
export function copyOnceItComes(text: Promise<string>): Promise<boolean> {
  const plainly = () => text.then((known) => navigator.clipboard.writeText(known)).then(() => true, () => false);
  try {
    const coming = text.then((known) => new Blob([known], { type: "text/plain" }));
    // A refused clipboard reads no blob, and a link that failed is told by whoever asked for it.
    coming.catch(() => {});
    return navigator.clipboard.write([new ClipboardItem({ "text/plain": coming })]).then(() => true, plainly);
  } catch {
    return plainly();
  }
}
