/** Named bodies as the script returned them: in the groups it nested them in. */

export interface Grouped {
  name: string;
  /** The groups it is in, outermost first; what a `printedTogether` prints as is one. */
  group?: string[];
}

export interface GroupNode<Body> {
  name: string;
  /** Unlike any other group's of the part. */
  path: string;
  /** Every body in it, those of the groups inside included. */
  bodies: Body[];
  rows: TreeRow<Body>[];
}

export type TreeRow<Body> = { group: GroupNode<Body> } | { body: Body };

/** The rows of the tree, in the order written; a part with no groups is its bodies. */
export function treeOf<Body extends Grouped>(bodies: readonly Body[]): TreeRow<Body>[] {
  const top: TreeRow<Body>[] = [];
  const groups = new Map<string, GroupNode<Body>>();
  for (const body of bodies) {
    let rows = top;
    let path = "";
    for (const name of body.group ?? []) {
      path += `/${name}`;
      let node = groups.get(path);
      if (!node) {
        node = { name, path, bodies: [], rows: [] };
        groups.set(path, node);
        rows.push({ group: node });
      }
      node.bodies.push(body);
      rows = node.rows;
    }
    rows.push({ body });
  }
  return top;
}
