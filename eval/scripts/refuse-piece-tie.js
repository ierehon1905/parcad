// Refusal: Op::SelectBody must refuse when multiple pieces tie ambiguously.
const gate = union(
  box(6, 6, 20).at(-12, 0, 10),
  box(6, 6, 20).at(12, 0, 10),
  box(30, 6, 4).at(0, 0, 22),
);
const [under] = gate.splitAt(20);
return under.piece({ at: "+z" });
