import { DEPTH, LID_T, WALL, WIDTH } from "./dimensions.js";

const LIP_H = 4;

/** The lid: a plate with a lip that sits inside the walls, `clearance` from them. */
export default function lid(clearance = 0.2) {
  const plate = box(WIDTH, DEPTH, LID_T);
  const lipWidth = WIDTH - 2 * WALL - 2 * clearance;
  const lipDepth = DEPTH - 2 * WALL - 2 * clearance;
  const lip = box(lipWidth, lipDepth, LIP_H).at(0, 0, -(LID_T + LIP_H) / 2);
  return plate.union(lip);
}
