#pragma once

// PARCAD: which faces of a shape a STEP writer made nothing of. See
// PARCAD-CHANGES.md.

#include "rust/cxx.h"

#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>
#include <NCollection_IndexedMap.hxx>
#include <STEPConstruct.hxx>
#include <STEPControl_Writer.hxx>
#include <StepRepr_RepresentationItem.hxx>
#include <TopExp.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <Transfer_FinderProcess.hxx>
#include <XSControl_TransferWriter.hxx>
#include <XSControl_WorkSession.hxx>

// The middle of each face of `shape` that `writer`, which has transferred it,
// holds no entity for: x, y, z after x, y, z.
inline rust::Vec<double> parcad_faces_left_out(const STEPControl_Writer& writer, const TopoDS_Shape& shape) {
  const occ::handle<Transfer_FinderProcess>& transferred = writer.WS()->TransferWriter()->FinderProcess();
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> faces;
  TopExp::MapShapes(shape, TopAbs_FACE, faces);
  rust::Vec<double> middles;
  for (int i = 1; i <= faces.Extent(); ++i) {
    // Without its location where it is not recorded with it.
    TopLoc_Location where;
    if (!STEPConstruct::FindEntity(transferred, faces(i), where).IsNull()) {
      continue;
    }
    GProp_GProps area;
    BRepGProp::SurfaceProperties(faces(i), area);
    const gp_Pnt middle = area.CentreOfMass();
    middles.push_back(middle.X());
    middles.push_back(middle.Y());
    middles.push_back(middle.Z());
  }
  return middles;
}
