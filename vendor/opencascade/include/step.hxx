#pragma once

// PARCAD: writing a STEP file that says what it holds, and which faces of a
// shape a STEP writer made nothing of. See PARCAD-CHANGES.md.

#include "rust/cxx.h"

#include <APIHeaderSection_MakeHeader.hxx>
#include <BRepGProp.hxx>
#include <BRep_Builder.hxx>
#include <GProp_GProps.hxx>
#include <Interface_CheckIterator.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedMap.hxx>
#include <STEPCAFControl_ActorWrite.hxx>
#include <STEPCAFControl_Controller.hxx>
#include <STEPConstruct.hxx>
#include <STEPConstruct_Part.hxx>
#include <STEPConstruct_RenderingProperties.hxx>
#include <STEPConstruct_Styles.hxx>
#include <STEPControl_Writer.hxx>
#include <StepBasic_ProductDefinition.hxx>
#include <StepData_Protocol.hxx>
#include <StepData_StepModel.hxx>
#include <StepData_StepWriter.hxx>
#include <StepGeom_Placement.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <StepRepr_Representation.hxx>
#include <StepRepr_RepresentationItem.hxx>
#include <StepShape_ShapeDefinitionRepresentation.hxx>
#include <StepVisual_ColourRgb.hxx>
#include <StepVisual_MechanicalDesignGeometricPresentationRepresentation.hxx>
#include <StepVisual_PresentationStyleAssignment.hxx>
#include <StepVisual_StyledItem.hxx>
#include <TopExp.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS_Compound.hxx>
#include <TransferBRep.hxx>
#include <TransferBRep_ShapeMapper.hxx>
#include <Transfer_FinderProcess.hxx>
#include <XSControl_TransferWriter.hxx>
#include <XSControl_WorkSession.hxx>

#include <ctime>
#include <map>
#include <memory>
#include <string>
#include <vector>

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

// A STEP file in the making: one product to a body, each with its own geometry
// where it stands. Its texts are marks, `parcad-text-N`, that the real ones are
// put in place of once it is written out.
struct ParcadStepOut {
  STEPControl_Writer writer;
  occ::handle<STEPCAFControl_ActorWrite> actor;
  TopoDS_Shape whole;
  std::vector<TopoDS_Shape> bodies;
  // Red, green and blue from 0 to 1; empty for a body with no colour.
  std::vector<std::vector<double>> colours;
};

inline occ::handle<TCollection_HAsciiString> parcad_step_mark(size_t text) {
  return new TCollection_HAsciiString(("parcad-text-" + std::to_string(text)).c_str());
}

inline std::unique_ptr<ParcadStepOut> parcad_step_out() {
  auto out = std::make_unique<ParcadStepOut>();
  // OCCT's own actor makes an assembly of every compound; this one of those it is told.
  occ::handle<STEPCAFControl_Controller> controller = new STEPCAFControl_Controller;
  out->actor = occ::down_cast<STEPCAFControl_ActorWrite>(controller->ActorWrite());
  out->actor->SetStdMode(false);
  out->writer.WS()->SetController(controller);
  out->writer.WS()->InitTransferReader(0);
  out->writer.Model(true);
  return out;
}

inline void parcad_step_out_body(ParcadStepOut& out, const TopoDS_Shape& body, rust::Slice<const double> colour) {
  // A compound of its own, or two bodies of one shape would be one product.
  TopoDS_Compound own;
  BRep_Builder builder;
  builder.MakeCompound(own);
  builder.Add(own, body);
  out.bodies.push_back(own);
  out.colours.emplace_back(colour.begin(), colour.end());
}

// The product a body's or the whole's compound was made, or null.
inline occ::handle<StepShape_ShapeDefinitionRepresentation> parcad_step_product(const ParcadStepOut& out, const TopoDS_Shape& shape) {
  const occ::handle<Transfer_FinderProcess>& transferred = out.writer.WS()->TransferWriter()->FinderProcess();
  occ::handle<StepShape_ShapeDefinitionRepresentation> product;
  transferred->FindTypedTransient(TransferBRep::ShapeMapper(transferred, shape), STANDARD_TYPE(StepShape_ShapeDefinitionRepresentation), product);
  return product;
}

// Make the file's entities. Texts 0 and 1 are the whole's id and name where it
// is an assembly, and the bodies' names follow. False where OCCT made no
// product of a body.
inline bool parcad_step_out_transfer(ParcadStepOut& out) {
  const bool assembly = out.bodies.size() > 1;
  if (assembly) {
    TopoDS_Compound whole;
    BRep_Builder builder;
    builder.MakeCompound(whole);
    for (const TopoDS_Shape& body : out.bodies) {
      builder.Add(whole, body);
    }
    out.actor->RegisterAssembly(whole);
    out.whole = whole;
  } else {
    out.whole = out.bodies.at(0);
  }
  // Without the graph of who refers to whom, which nothing here asks for.
  if (out.writer.Transfer(out.whole, STEPControl_AsIs, false) != IFSelect_RetDone) {
    return false;
  }

  occ::handle<StepData_StepModel> model = out.writer.Model();
  if (assembly) {
    const occ::handle<StepShape_ShapeDefinitionRepresentation> product = parcad_step_product(out, out.whole);
    if (product.IsNull()) {
      return false;
    }
    STEPConstruct_Part part;
    part.ReadSDR(product);
    part.SetPid(parcad_step_mark(0));
    part.SetPname(parcad_step_mark(1));
  }
  std::map<occ::handle<StepBasic_ProductDefinition>, size_t> text_of;
  std::map<std::vector<double>, occ::handle<StepVisual_PresentationStyleAssignment>> painted;
  for (size_t body = 0; body < out.bodies.size(); ++body) {
    const size_t text = 2 + body;
    const occ::handle<StepShape_ShapeDefinitionRepresentation> product = parcad_step_product(out, out.bodies[body]);
    if (product.IsNull()) {
      return false;
    }
    STEPConstruct_Part part;
    part.ReadSDR(product);
    part.SetPid(parcad_step_mark(text));
    part.SetPname(parcad_step_mark(text));
    text_of.emplace(part.PD(), text);

    // Not given the session: it would build that graph, and again for each body.
    STEPConstruct_Styles styles;
    const std::vector<double>& colour = out.colours[body];
    const occ::handle<StepRepr_Representation> geometry = product->UsedRepresentation();
    for (int i = 1; i <= geometry->NbItems(); ++i) {
      const occ::handle<StepRepr_RepresentationItem> item = geometry->ItemsValue(i);
      if (item->IsKind(STANDARD_TYPE(StepGeom_Placement))) {
        continue;
      }
      item->SetName(parcad_step_mark(text));
      if (colour.size() != 3) {
        continue;
      }
      occ::handle<StepVisual_PresentationStyleAssignment>& paint = painted[colour];
      if (paint.IsNull()) {
        const occ::handle<StepVisual_ColourRgb> rgb = new StepVisual_ColourRgb;
        rgb->Init(new TCollection_HAsciiString(""), colour[0], colour[1], colour[2]);
        paint = styles.MakeColorPSA(item, rgb, nullptr, STEPConstruct_RenderingProperties());
      }
      styles.AddStyle(item, paint, nullptr);
    }
    occ::handle<StepVisual_MechanicalDesignGeometricPresentationRepresentation> look;
    if (styles.CreateMDGPR(geometry->ContextOfItems(), look, model)) {
      model->AddWithRefs(look);
    }
  }
  for (int i = 1; i <= model->NbEntities(); ++i) {
    const auto placed = occ::down_cast<StepRepr_NextAssemblyUsageOccurrence>(model->Value(i));
    if (placed.IsNull()) {
      continue;
    }
    const auto body = text_of.find(placed->RelatedProductDefinition());
    if (body != text_of.end()) {
      placed->SetName(parcad_step_mark(body->second));
    }
  }
  return true;
}

inline rust::Vec<double> parcad_step_out_faces_left_out(const ParcadStepOut& out) {
  return parcad_faces_left_out(out.writer, out.whole);
}

// The file, with marks for its texts. The header's start at `first`: the file's
// name, the system it comes from, and `lines` lines of description. Empty where
// it cannot be made.
inline std::unique_ptr<std::string> parcad_step_out_text(ParcadStepOut& out, size_t first, size_t lines) {
  auto text = std::make_unique<std::string>();
  occ::handle<StepData_StepModel> model = out.writer.Model();
  const auto protocol = occ::down_cast<StepData_Protocol>(model->Protocol());
  if (protocol.IsNull()) {
    return text;
  }

  char now[] = "YYYY-MM-DDThh:mm:ss+00:00";
  const std::time_t seconds = std::time(nullptr);
  std::strftime(now, sizeof now, "%Y-%m-%dT%H:%M:%S+00:00", std::gmtime(&seconds));
  const occ::handle<TCollection_HAsciiString> unsaid = new TCollection_HAsciiString("");
  occ::handle<NCollection_HArray1<occ::handle<TCollection_HAsciiString>>> description = new NCollection_HArray1<occ::handle<TCollection_HAsciiString>>(1, int(lines));
  for (size_t line = 0; line < lines; ++line) {
    description->SetValue(int(line) + 1, parcad_step_mark(first + 2 + line));
  }
  model->ClearHeader();
  APIHeaderSection_MakeHeader header;
  header.SetName(parcad_step_mark(first));
  header.SetTimeStamp(new TCollection_HAsciiString(now));
  header.SetAuthorValue(1, unsaid);
  header.SetOrganizationValue(1, unsaid);
  header.SetOriginatingSystem(parcad_step_mark(first + 1));
  header.SetAuthorisation(unsaid);
  header.SetDescription(description);
  header.Apply(model);

  StepData_StepWriter writer(model);
  writer.SendModel(protocol);
  if (!writer.CheckList().IsEmpty(true)) {
    return text;
  }
  for (int i = 1; i <= writer.NbLines(); ++i) {
    const occ::handle<TCollection_HAsciiString> line = writer.Line(i);
    text->append(line->ToCString(), line->Length());
    text->push_back('\n');
  }
  return text;
}
