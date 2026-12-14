import * as size from "./dimensions.js";
export * from "./dimensions.js";

/** The open box: a block hollowed down to a floor one wall thick. */
export function base() {
  const outer = box(size.WIDTH, size.DEPTH, size.HEIGHT);
  const hollowWidth = size.WIDTH - 2 * size.WALL;
  const hollowDepth = size.DEPTH - 2 * size.WALL;
  const hollow = box(hollowWidth, hollowDepth, size.HEIGHT).at(0, 0, size.WALL);
  return outer.cut(hollow);
}
