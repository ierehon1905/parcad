/**
 * The photo in the window the user has: its frames come over Tauri's own
 * transport, as raw bytes, which no browser test takes.
 */

/** How far the photo's pixels are from one flat colour, and what the panel says it is traced on. */
const photoOnScreen = () =>
  browser.execute(() => {
    const canvas = document.querySelector("#photo");
    const { data } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
    let least = 255;
    let most = 0;
    for (let i = 0; i < data.length; i += 4) {
      least = Math.min(least, data[i + 1]);
      most = Math.max(most, data[i + 1]);
    }
    const save = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Save PNG");
    const pressed = [...document.querySelectorAll('button[aria-pressed="true"]')].map((b) => b.textContent.trim());
    return {
      width: canvas.width,
      height: canvas.height,
      shown: canvas.style.opacity === "1",
      range: most - least,
      settled: !save.disabled,
      on: ["GPU", "CPU"].find((name) => pressed.includes(name)),
    };
  });

const pressIfThere = (label) =>
  browser.execute((label) => {
    const button = [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === label);
    button?.click();
    return Boolean(button);
  }, label);

async function settledPhoto() {
  let seen;
  try {
    await browser.waitUntil(
      async () => {
        seen = await photoOnScreen();
        return seen.shown && seen.settled;
      },
      { timeout: 30_000 },
    );
  } catch {
    throw new Error(`the photo never settled: ${JSON.stringify(seen)}`);
  }
  if (seen.range < 60) throw new Error(`the photo is all one colour: ${JSON.stringify(seen)}`);
  return seen;
}

describe("the photo in the desktop window", () => {
  before(async function () {
    const status = await browser.$("#status");
    await browser.waitUntil(async () => (await status.getAttribute("data-state")) === "built", { timeout: 20_000 });
    // Offered only where a renderer sits beside the app: tools/build-photo.sh.
    if (!(await pressIfThere("Photo"))) this.skip();
  });

  for (const on of ["GPU", "CPU"]) {
    it(`takes the part on the ${on}`, async function () {
      if (!(await pressIfThere(on)) && (await photoOnScreen()).on !== on) this.skip();
      const seen = await settledPhoto();
      if (seen.on && seen.on !== on) throw new Error(`asked for the ${on}, the photo is from the ${seen.on}`);
    });
  }

  after(async () => {
    await pressIfThere("GPU");
    await pressIfThere("Model");
  });
});
