// What each gallery picture shows: the STLs export_part wrote, their colours, and where the camera stands.
export type Body = { stl: string; color: string; /** Raised off the part it sits on, in mm, so both can be seen. */ lift?: number };
export type Picture = { file: string; bodies: Body[]; from?: [number, number, number]; zoomOut?: number };

const CREAM = "#efe6d3";
const ORANGE = "#f2683c";
const SLATE = "#4a515c";
const BLUE = "#6ea8fe";
const GREEN = "#7bd88f";
const GOLD = "#f5b942";

export const PICTURES: Picture[] = [
  { file: "pleated-shade", bodies: [{ stl: "pleated-shade", color: CREAM }] },
  { file: "twisted-planter", bodies: [{ stl: "twisted-planter-planter", color: GREEN }, { stl: "twisted-planter-saucer", color: CREAM }] },
  { file: "screw-top-jar", bodies: [{ stl: "screw-top-jar-jar", color: CREAM }, { stl: "screw-top-jar-cap", color: ORANGE, lift: 26 }], from: [0.8, -1, 0.45] },
  { file: "spur-gears", bodies: [{ stl: "spur-gears-pinion", color: ORANGE }, { stl: "spur-gears-wheel", color: CREAM }] },
  { file: "wash-bottle", bodies: [{ stl: "wash-bottle", color: BLUE }], from: [0.5, -1, 0.5] },
  { file: "plate-stand", bodies: [{ stl: "plate-stand", color: CREAM }] },
  { file: "pipe-tee", bodies: [{ stl: "pipe-tee", color: GOLD }] },
  { file: "flange", bodies: [{ stl: "flange", color: CREAM }] },
  { file: "manifold-block", bodies: [{ stl: "manifold-block", color: BLUE }] },
  { file: "knurled-knob", bodies: [{ stl: "knurled-knob", color: SLATE }] },
  { file: "hydraulic-line", bodies: [{ stl: "hydraulic-line", color: ORANGE }] },
  { file: "heat-sink", bodies: [{ stl: "heat-sink", color: CREAM }] },
  { file: "hole-coupon", bodies: [{ stl: "hole-coupon", color: CREAM }], from: [0.55, -1, 1.1] },
];
