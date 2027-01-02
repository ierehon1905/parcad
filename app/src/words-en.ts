/**
 * The words of the chat's page, and of the controls it shares with the window.
 *
 * English is here, and is the measure of every other language: each is a file of
 * `viewer/languages/` with these same names, which the page asks the server for
 * (`viewer/speaking.ts`). The window never picks another.
 *
 * What the model reads, what the server says and what a person named stay as
 * they are.
 */

export const EN = {
  // A page of the chat waiting for its part, or saying why there is none.
  waiting: "Waiting for the part…",
  building: "Building the part…",
  buildingFor: (seconds: number) => `Building the part… ${seconds} s`,
  unpacking: "Unpacking the mesh…",
  readingParts: "Reading your parts…",
  notPassed: "This chat did not pass the part to its viewer.",
  openInApp: "It is open in ParCAD.",
  notBuilt: "The part did not build.",
  notOpened: "The part did not open.",
  listNotPassed: "This chat did not pass the list of parts to the page.",
  unreadable: (format: string) => `The server sent a part this viewer cannot read (${format}); update ParCAD.`,
  unnamed: "The server sent neither a project name nor a script with the part; update ParCAD.",
  noChat: (why: string) => `Could not reach the chat client: ${why}`,

  // Under the part.
  mm: "mm",
  mm3: "mm³",
  /** What stands before the tenths of a number. */
  decimal: ".",
  addingDetail: "adding detail…",
  simplified: "simplified view",
  tapToPin: "Tap to pin a spot",
  dragToDraw: "Drag to draw",
  clickToPin: "Click to pin a spot",
  clickOrPencil: "Click to pin a spot · take the pencil to circle or paint an area",
  dragOrClick: "Drag to circle or paint an area · click to pin a spot",
  /** Short, for a narrow card. */
  marked: (n: number) => `${n} marked`,
  spotsMarked: (n: number) => (n === 1 ? "1 spot marked" : `${n} spots marked`),
  forAssistant: " for the assistant",
  marksNotPassed: " · this chat does not pass marks on",
  clear: "clear",
  clearMarks: "Clear the marks",

  // Over the part.
  shownAs: "Shown as",
  model: "Model",
  modelText: "The part as it is used.",
  print: "Print",
  printText: "Its pieces on your printer's bed, the way they print. One that does not fit is red.",
  photo: "Photo",
  photoText: "Lit and photographed as you turn it. It sharpens once you stop.",
  expand: "Expand",
  restore: "Restore",
  backToChat: "Back to chat",
  more: "More",
  draw: "Draw on the part",
  drawText: "Circle or paint a place, and the assistant reads where it is. Press again to turn the part.",
  bodies: "Bodies",
  allBodies: (n: number) => `${n} bodies`,
  someBodies: (shown: number, all: number) => `${shown} of ${all} bodies`,
  fold: (group: string) => `Fold ${group}`,
  unfold: (group: string) => `Unfold ${group}`,
  movement: "Movement",
  move: (what: string) => `Move ${what}`,
  stop: (what: string) => `Stop ${what}`,

  section: "Section",
  sectionText: "Cut the part open on a plane, to see a wall or a pocket from inside. The same section an agent asks for by name through evaluate_part.",
  /** Beside its icon, before the switch. */
  // Only for a page a chat kept from before 0.0.110, which asks the server for it.
  sectionLabel: "section",
  off: "off",
  noSection: "No section",
  noSectionText: "The whole part.",
  cutAcross: (axis: string) => `Cut across ${axis}`,
  cutAcrossText: (axis: string) => `Cut the part open on a plane square to the ${axis} axis, through its middle. Move the plane with the slider that appears.`,
  flip: "Flip the cut",
  flipText: "Keep the other half.",

  // The part's public link.
  share: "Share",
  sharedText: "Anyone with the link can open, download and copy this part.",
  copyLink: "Copy link",
  makingLink: "Making the link…",
  linkCopied: "Copied",
  stopSharing: "Stop sharing",
  linkNotPassed: "This chat did not pass the request on. Ask the assistant for a link.",

  // A photo of the part.
  photoSetup: "Setting up the photo…",
  secondsLeft: (seconds: number) => `about ${seconds} s left`,
  secondsSoFar: (seconds: number) => `${seconds} s so far`,
  photoLoading: (percent: number) => `Loading the photo… ${percent}%`,
  noPhoto: (why: string) => `No photo: ${why}`,
  photoAgain: "Choose Photo again to go on.",
  scenes: {
    studio: ["Studio", "A white sweep under soft boxes."],
    window: ["Window", "Daylight from one side: ribs and layers stand out."],
    clay: ["Clay", "Every body in one grey, to judge the form alone."],
    dark: ["Dark", "Rim light on black."],
    outdoor: ["Outdoor", "Low sun and an open sky."],
  } as Scenes,
  material: "Material",
  asInScript: "As in the script",
  materials: {
    pla: "PLA",
    silk_pla: "Silk PLA",
    petg: "PETG",
    clear_petg: "Clear PETG",
    tpu: "TPU",
    resin: "Resin",
    anodised_aluminium: "Anodised aluminium",
    matte_anodised: "Matte anodised",
    black_anodised: "Black anodised",
    blasted_aluminium: "Blasted aluminium",
    satin_steel: "Satin steel",
    steel: "Steel",
    brass: "Brass",
  } as Materials,
  layers: "Layers",
  layerLines: "Layer lines",
  layerLinesText: "As it comes off the printer: 0.2 mm layers, along the way each body stands on the bed.",

  // My parts.
  myParts: "My parts",
  search: "Search",
  searchHint: "Search parts, folders, tags",
  noMatch: (query: string) => `Nothing matches “${query}”.`,
  emptyFolder: "This folder has no parts.",
  recent: "Recent",
  allParts: "All parts",
  examples: "Examples",
  examplesFirst: "Examples to look at",
  parts: (n: number) => `${n} part${n === 1 ? "" : "s"}`,
  backTo: (place: string) => `Back to ${place}`,
  /** The day a part is deleted unless it is used before. */
  until: (day: string) => `until ${day}`,
  day: (date: Date) => date.toLocaleDateString("en-GB", { day: "numeric", month: "short" }),
  justNow: "just now",
  ago: (n: number, unit: Unit) => (unit === "day" && n === 1 ? "yesterday" : `${n} ${{ minute: "min", hour: "h", day: "days" }[unit]} ago`),
  // To a person not signed in. A press on `signIn` says the ask in the chat, where the assistant's call gets the sign-in.
  haveParts: "Already have parts here? They show once you sign in.",
  showMine: "Show my ParCAD parts",
  signIn: "Sign in",
  signInToShare: "Sign in to get a link to this part. Anyone who has it can open the part.",
  signInToKeep: "Without an account this part is kept for about a day. Sign in to keep it.",
  askToKeep: "Save this part to my ParCAD account",
  signInInChat: "Allow the message in the chat, and the assistant will ask you to sign in.",
  whatFirst: "What should we make first?",
  ask: "Ask in the chat",
  sending: "Sending…",
  notTaken: "The chat did not take it. Type it in the chat.",
  /** By the example each comes near to; in English as the sign-in offers them (`FIRST_REQUESTS`). */
  requests: {
    "twisted-planter": "a twisted planter for a small succulent, about 80 mm tall, with a saucer",
    "screw-top-jar": "a little jar with a screw-on lid for my spare screws, 40 mm across",
    "knurled-knob": "a new volume knob for my amp, 30 mm wide, the shaft is 6 mm with one flat side",
  },
  /** What is sent to the chat. */
  request: (part: string) => `With ParCAD, make ${part}.`,
};

export type Words = typeof EN;
export type Unit = "minute" | "hour" | "day";
type Scenes = Record<"studio" | "window" | "clay" | "dark" | "outdoor", [name: string, text: string]>;
type Materials = Record<
  | "pla"
  | "silk_pla"
  | "petg"
  | "clear_petg"
  | "tpu"
  | "resin"
  | "anodised_aluminium"
  | "matte_anodised"
  | "black_anodised"
  | "blasted_aluminium"
  | "satin_steel"
  | "steel"
  | "brass",
  string
>;

/** Something to say, in whichever language is read: a server's own words are said as they came. */
export type Said = string | ((words: Words) => string);
export const said = (what: Said, language: Words) => (typeof what === "string" ? what : what(language));
