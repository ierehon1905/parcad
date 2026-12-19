// A two-colour tag printed as one object: a 40 x 20 x 3 base and a 30 x 4 x 0.6 stripe resting on it.
const base = box(40, 20, 3).at(0, 0, 1.5).material({ color: "#202020" });
const stripe = box(30, 4, 0.6).at(0, 0, 3.3).material({ color: "#3cb043" });
return { tag: printedTogether({ base, stripe }), checks: [{ touching: ["base", "stripe"] }] };
