// Refusal: passing a multi-body group to a single-solid op (.fillet()).
const pcb = box(40, 25, 1.6);
const usb = box(9, 7.5, 3.2).at(16, 0, 2.4);
return group({ pcb, usb }).fillet(1);
