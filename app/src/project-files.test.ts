import { describe, expect, test } from "bun:test";

import { rewriteImports } from "./project-files";

describe("renaming a module", () => {
  test("rewrites the imports that name it, written from each file", () => {
    const part = 'import { slab } from "./keys.js";\nimport { W } from "./lib.js";\nreturn slab(W);';
    expect(rewriteImports(part, "part.js", "keys.js", "bodies/keys.js")).toBe(
      'import { slab } from "./bodies/keys.js";\nimport { W } from "./lib.js";\nreturn slab(W);',
    );
    const nested = "import { W } from '../lib.js';\nexport const K = W;";
    expect(rewriteImports(nested, "bodies/keys.js", "lib.js", "shared.js")).toBe("import { W } from '../shared.js';\nexport const K = W;");
  });

  test("leaves a string that only looks like the path alone", () => {
    const text = 'note("./keys.js", 1);\nimport { slab } from "./keys.js";';
    expect(rewriteImports(text, "part.js", "keys.js", "pieces.js")).toBe('note("./keys.js", 1);\nimport { slab } from "./pieces.js";');
  });
});
