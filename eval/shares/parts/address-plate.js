// so everyone knows where she lives
const plate = box(130, 50, 3).at(0, 0, 1.5);
const lines = text("MARY EXAMPLE\n14 ELM STREET APT 5\n+1 555 0134", 7, 0.8).at(0, 0, 3.4);
return plate.union(lines);
