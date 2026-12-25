/**
 * The requests offered to a person with no parts yet, ready to send: the ones
 * the sign-in's last screen offers (`FIRST_REQUESTS` in edge/src/pages.ts; a
 * test holds the two together), each with the example it comes near to.
 */
export const FIRST_REQUESTS = [
  { example: "twisted-planter", part: "a twisted planter for a small succulent, about 80 mm tall, with a saucer" },
  { example: "screw-top-jar", part: "a little jar with a screw-on lid for my spare screws, 40 mm across" },
  { example: "knurled-knob", part: "a new volume knob for my amp, 30 mm wide, the shaft is 6 mm with one flat side" },
] as const;

export const asked = (part: string) => `With ParCAD, make ${part}.`;
