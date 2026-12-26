// Every picture on a directory card: what was asked, which part it shows, and how the viewer stood when it was taken.
// To add or change one, and what happens to the old address: site/README.md, "The pictures on the directory cards".

/** What is done in the viewer before the picture, in the picture's own pixels before the 2x. */
export type Step =
  | { press: string } // a button or a tab, by its words
  | { drag: Line } // with the left button: turns the part, moves a slider
  | { pan: Line }
  | { zoom: number } // wheel units, negative is closer
  | { section: number } // mm along the axis already pressed
  | { wait: number }; // ms

type Line = [x0: number, y0: number, x1: number, y1: number];

export interface Picture {
  /** Begins the file's name; the rest is a hash of the picture. */
  name: string;
  /** The words in the chat bubble over it, the ones the part was really built from. */
  prompt: string;
  /** What it is here to show, so two pictures on a card do not show the same thing. */
  shows: string;
  /** The part on the shelf that is opened; without one, the person's list of parts is. */
  part?: string;
  size: [width: number, height: number];
  steps: Step[];
}

/** The parts the viewer finds saved: a title, and its script from here or from `examples/`. */
export const SHELF: Record<string, string> = {
  "Lace folding fan": "parts/fan.js",
  "Pendant lamp": "parts/lamp.js",
  "Pocket radio": "parts/radio.js",
  "Twisted vase": "parts/vase.js",
  "Lotus tea light holder": "parts/lotus.js",
  "Ship propeller": "parts/propeller.js",
  "Lighthouse lens": "../../../examples/showpieces/lighthouse-lens.js",
};

/** On the shelf too, from the folder PARCAD_PRIVATE_PARTS names: a part that is not ours to publish as a script. */
export const PRIVATE_SHELF: Record<string, string> = {
  "Knob controller": "knob-controller.js",
};

export const PICTURES: Picture[] = [
  {
    name: "fan",
    prompt: "Design a folding fan with lace-like pierced sticks that fade from deep red to gold, on one rivet, and one slider that opens the whole fan.",
    shows: "a slider that moves the part",
    part: "Lace folding fan",
    size: [960, 640],
    steps: [{ drag: [140, 583, 930, 583] }, { drag: [600, 300, 632, 385] }, { zoom: -60 }, { pan: [600, 300, 690, 300] }],
  },
  {
    name: "lamp",
    prompt: "Design a pendant lamp shade made of thin slats that twist around a glowing bulb, in warm orange, 220 mm across, for an E27 socket.",
    shows: "the Photo tab",
    part: "Pendant lamp",
    size: [960, 640],
    steps: [{ press: "Photo" }, { wait: 12_000 }],
  },
  {
    name: "radio",
    prompt: "Design a 1960s style pocket radio case: soft rounded cream body, a round speaker grille with holes in a sunflower spiral, and a big orange tuning dial I can turn with a slider.",
    shows: "a section",
    part: "Pocket radio",
    size: [960, 640],
    steps: [{ press: "X" }, { section: 27 }, { zoom: -90 }, { drag: [600, 320, 606, 310] }, { pan: [600, 300, 620, 306] }],
  },
  {
    name: "vase",
    prompt: "Design a twisted vase, 190 mm tall, with deep spiral lobes that swirl from the foot to the lip. Glossy and bright.",
    shows: "the Print tab",
    part: "Twisted vase",
    size: [960, 640],
    steps: [{ press: "Print" }, { wait: 1500 }, { zoom: 620 }, { drag: [600, 300, 600, 308] }, { pan: [600, 300, 600, 252] }],
  },
  {
    name: "list",
    prompt: "Show my parts.",
    shows: "the list of saved parts",
    size: [780, 476],
    steps: [{ wait: 15_000 }],
  },
];

/** A directory's card, its pictures in order, and what it takes. */
export interface Card {
  /** Where the card is edited. */
  form: string;
  least: number;
  most: number;
  leastWidth: number;
  pictures: string[];
}

export const CARDS: Record<string, Card> = {
  // https://claude.com/docs/connectors/building/submission.md, "Carousel screenshots for MCP Apps": PNG, no prompt in the picture, no video.
  claude: {
    form: "https://claude.ai/directory/manage/parcad/edit, Branding & media, Carousel images",
    least: 3,
    most: 5,
    leastWidth: 1000,
    pictures: ["fan", "lamp", "radio", "vase", "list"],
  },
};
