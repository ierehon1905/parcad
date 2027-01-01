// Two equal ring grooves at one height, crossing on the side of a block. Where
// two tubes of one radius cross they are tangent above and below, and the
// crossing goes through itself there. The kernel lost the whole block over it.
const block = box(12, 12, 8);
const first = torus(2, 0.5).at(-3, -7, 0);
const second = torus(2.5, 0.5).at(-6, -5, 0);
return block.cut(first).cut(second);
