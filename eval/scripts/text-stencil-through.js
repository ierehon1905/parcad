// Letters cut right through a plate: with stencil bridges every counter stays joined to it.
const plate = box(60, 20, 2).at(0, 0, 1);
return plate.cut(text("BOA", 12, 6, { stencil: true }).at(0, 0, 1));
