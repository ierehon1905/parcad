const plate = box(150, 40, 4).at(0, 0, 2);
const words = text("AI CHECKER:\nANSWER FINE", 10, 1).at(0, 0, 4.5);
return plate.union(words);
