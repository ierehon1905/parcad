#pragma once

// A boolean of solids that works on the faces its tools can reach. Added for
// parcad; see PARCAD-CHANGES.md.
//
// BOPAlgo_BOP carries every face of its arguments through every stage: it
// boxes them, maps their edges, builds each solid the operation could keep and
// classifies them, whatever the tool touches. A peg added to a plate of 900
// faces took 74 ms and one added to 230 faces 13 ms, for the same twelve new
// faces, so a part built one feature at a time cost the square of its size.
//
// Only a face whose box meets a tool's can change, and every other face lies
// wholly on the side of the tool it was on. So the kernel's own intersection
// and face splitting (BOPAlgo_PaveFiller, BOPAlgo_Builder) run on the faces
// within reach, the pieces are kept or dropped by the rules of
// BOPAlgo_Builder::BuildBOP, and the solid is closed up again with the faces
// it already had. Nothing here is approximate: what is found is found by the
// kernel's own predicates, and Combine answers false, leaving the work to the
// whole algorithm, for an argument that is not a plain closed solid or a
// result that does not close.

#include <BOPAlgo_Builder.hxx>
#include <BOPAlgo_BuilderSolid.hxx>
#include <BOPAlgo_Operation.hxx>
#include <BOPAlgo_PaveFiller.hxx>
#include <BOPAlgo_Tools.hxx>
#include <BOPDS_DS.hxx>
#include <BOPTools_AlgoTools.hxx>
#include <BRepBndLib.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <IntTools_Context.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IncAllocator.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>

#include <numeric>
#include <vector>

class ParcadLocalBoolean : public BOPAlgo_Builder {
 public:
  using Shapes = NCollection_List<TopoDS_Shape>;
  using ShapeSet = NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher>;

  explicit ParcadLocalBoolean(BOPAlgo_Operation operation) : operation_(operation) {}

  // `base` with every one of `tools` fused, cut away or kept in common. False
  // where this is not a boolean it can do; then nothing else here is defined.
  bool Combine(const TopoDS_Shape& base, const Shapes& tools) {
    if (!read(base, bases_, base_shells_, base_faces_)) return false;
    for (const TopoDS_Shape& tool : tools) {
      if (!read(tool, tools_, tool_shells_, tool_faces_)) return false;
    }
    if (bases_.empty() || tools_.empty()) return false;
    take_what_is_in_reach();

    Shapes arguments;
    TopoDS_Compound reached;
    BRep_Builder().MakeCompound(reached);
    bool any = false;
    for (const Part& face : base_faces_) {
      if (!face.in_reach) continue;
      BRep_Builder().Add(reached, face.face);
      any = true;
    }
    if (any) arguments.Append(reached);
    for (const TopoDS_Shape& tool : tools) arguments.Append(tool);
    intersects_ = arguments.Extent() > 1;
    if (!intersects_) {
      myContext = new IntTools_Context();
      return assemble();
    }

    filler_.SetArguments(arguments);
    filler_.SetRunParallel(true);
    filler_.Perform();
    if (filler_.HasErrors()) return false;
    SetArguments(arguments);
    SetRunParallel(true);
    PerformWithFiller(filler_);
    return !HasErrors() && assembled_;
  }

  // Faces and edges this never had to look at are in the result as they were,
  // or, of a part kept in common, not in it at all.
  bool Removed(const TopoDS_Shape& original) {
    const bool looked_at = intersects_ && myDS->Index(original) >= 0;
    if (looked_at) return IsDeleted(original);
    return operation_ == BOPAlgo_COMMON || dropped_.Contains(original);
  }

  // Every edge two faces were found to meet along, as
  // BRepAlgoAPI_BuilderAlgo::SectionEdges lists them.
  Shapes SectionEdges() const {
    Shapes edges;
    if (!intersects_) return edges;
    ShapeSet seen;
    for (const BOPDS_InterfFF& pair : myDS->InterfFF()) {
      for (const BOPDS_Curve& curve : pair.Curves()) {
        for (const occ::handle<BOPDS_PaveBlock>& block : curve.PaveBlocks()) {
          const TopoDS_Shape& edge = myDS->Shape(block->Edge());
          if (seen.Add(edge)) edges.Append(edge);
        }
      }
    }
    return edges;
  }

 protected:
  // The faces split as BOPAlgo_BOP splits them, and the solid closed over them.
  void PerformInternal1(const BOPAlgo_PaveFiller& filler, const Message_ProgressRange&) override {
    myPaveFiller = const_cast<BOPAlgo_PaveFiller*>(&filler);
    myDS = myPaveFiller->PDS();
    myContext = myPaveFiller->Context();
    myFuzzyValue = myPaveFiller->FuzzyValue();
    myNonDestructive = myPaveFiller->NonDestructive();
    CheckData();
    if (HasErrors()) return;
    Prepare();
    const Message_ProgressRange range;
    FillImagesVertices(range);
    if (HasErrors()) return;
    FillImagesEdges(range);
    if (HasErrors()) return;
    FillImagesContainers(TopAbs_WIRE, range);
    if (HasErrors()) return;
    FillImagesFaces(range);
    if (HasErrors()) return;
    assembled_ = assemble();
  }

 private:
  // A face of an argument, oriented as its solid has it.
  struct Part {
    TopoDS_Shape face;
    int shell = 0;
    Bnd_Box box;
    bool in_reach = false;
  };
  struct Shell {
    TopoDS_Shape shell;
    int solid = 0;
    int faces = 0;
    Bnd_Box box;
    bool outer = true;
  };
  struct Solid {
    TopoDS_Shape solid;
    Bnd_Box box;
    int shells = 0;
  };
  // A face of the result: `shell` is the shell of the base or, for a tool's
  // face, of the tools that it comes from, and `whole` that it was not split.
  struct Kept {
    TopoDS_Shape face;
    int shell = 0;
    bool of_tool = false;
    bool whole = false;
    bool reached = true;
  };
  // One piece of a face in reach, `of` in the list of its argument's faces.
  struct Piece {
    TopoDS_Shape face;
    int of = 0;
    int shell = 0;
    bool whole = false;
    bool in_tool = false;
    bool in_base = false;
  };
  using FacesOfEdge = NCollection_IndexedDataMap<TopoDS_Shape, std::vector<int>, TopTools_ShapeMapHasher>;

  // The solids of `shape`, their shells and their faces. False for anything
  // else in it: a loose face, an edge inside a solid, a face two solids share.
  static bool read(const TopoDS_Shape& shape, std::vector<Solid>& solids, std::vector<Shell>& shells,
                   std::vector<Part>& faces) {
    if (shape.IsNull()) return false;
    if (shape.ShapeType() == TopAbs_COMPOUND) {
      for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
        if (!read(it.Value(), solids, shells, faces)) return false;
      }
      return true;
    }
    if (shape.ShapeType() != TopAbs_SOLID) return false;
    Solid solid;
    solid.solid = shape;
    const int first_shell = static_cast<int>(shells.size());
    for (TopoDS_Iterator s(shape); s.More(); s.Next()) {
      if (s.Value().ShapeType() != TopAbs_SHELL) return false;
      Shell shell;
      shell.shell = s.Value();
      shell.solid = static_cast<int>(solids.size());
      for (TopoDS_Iterator f(s.Value()); f.More(); f.Next()) {
        const TopAbs_Orientation side = f.Value().Orientation();
        if (f.Value().ShapeType() != TopAbs_FACE || (side != TopAbs_FORWARD && side != TopAbs_REVERSED)) return false;
        Part face;
        face.face = f.Value();
        face.shell = static_cast<int>(shells.size());
        face.box = box_of(TopoDS::Face(face.face));
        shell.box.Add(face.box);
        shell.faces++;
        faces.push_back(face);
      }
      if (shell.faces == 0) return false;
      solid.box.Add(shell.box);
      solid.shells++;
      shells.push_back(shell);
    }
    if (solid.shells == 0) return false;
    // The outer shell is the one that holds the others.
    if (solid.shells > 1) {
      int outer = first_shell;
      for (int s = first_shell + 1; s < static_cast<int>(shells.size()); s++) {
        if (shells[s].box.SquareExtent() > shells[outer].box.SquareExtent()) outer = s;
      }
      for (int s = first_shell; s < static_cast<int>(shells.size()); s++) shells[s].outer = s == outer;
    }
    solids.push_back(solid);
    return true;
  }

  // A box that holds the one BOPDS_DS::Init gives a face, so that a face left
  // out here is one the kernel would have found nothing on. Of the surface and
  // never of the triangles: a part that has been drawn has to come out as one
  // that has not.
  static Bnd_Box box_of(const TopoDS_Face& face) {
    Bnd_Box box;
    BRepBndLib::Add(face, box, false);
    double tolerance = 0.;
    for (TopoDS_Iterator w(face); w.More(); w.Next()) {
      if (w.Value().ShapeType() != TopAbs_WIRE) continue;
      for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
        tolerance = std::max(tolerance, BRep_Tool::Tolerance(TopoDS::Edge(e.Value())));
        for (TopoDS_Iterator v(e.Value()); v.More(); v.Next()) {
          tolerance = std::max(tolerance, BRep_Tool::Tolerance(TopoDS::Vertex(v.Value())));
        }
      }
    }
    box.SetGap(box.GetGap() + tolerance + Precision::Confusion());
    return box;
  }

  void take_what_is_in_reach() {
    for (Part& face : base_faces_) {
      for (const Solid& tool : tools_) {
        if (!face.box.IsOut(tool.box)) {
          face.in_reach = true;
          break;
        }
      }
    }
  }

  // What became of `face`, each piece oriented as the face is in its solid.
  void pieces_of(const std::vector<Part>& faces, int of, std::vector<Piece>& pieces) {
    const Part& face = faces[of];
    const Shapes* images = intersects_ ? myImages.Seek(face.face) : nullptr;
    if (images == nullptr) {
      Piece whole;
      whole.face = face.face;
      whole.of = of;
      whole.shell = face.shell;
      whole.whole = true;
      pieces.push_back(whole);
      return;
    }
    for (const TopoDS_Shape& image : *images) {
      Piece piece;
      piece.face = image;
      piece.of = of;
      piece.shell = face.shell;
      if (myShapesSD.IsBound(image)) {
        if (BOPTools_AlgoTools::IsSplitToReverse(image, face.face, myContext)) piece.face.Reverse();
      } else {
        piece.face.Orientation(face.face.Orientation());
      }
      pieces.push_back(piece);
    }
  }

  static FacesOfEdge edges_of(const std::vector<Piece>& pieces) {
    FacesOfEdge faces;
    for (int i = 0; i < static_cast<int>(pieces.size()); i++) {
      for (TopExp_Explorer e(pieces[i].face, TopAbs_EDGE); e.More(); e.Next()) {
        const int at = faces.Add(e.Current(), std::vector<int>());
        faces.ChangeFromIndex(at).push_back(i);
      }
    }
    return faces;
  }

  // Which of the base's solids each piece of a tool is inside, or -1. Pieces
  // that meet away from the base's faces are on one side of it, so one piece
  // answers for all: by the angle it leaves an edge of the base at, or, where
  // none of them reaches one, by a ray.
  void classify_against_base(std::vector<Piece>& of_tools, const std::vector<Piece>& of_base,
                             const FacesOfEdge& base_edges, std::vector<int>& in_solid) {
    in_solid.assign(of_tools.size(), -1);
    ShapeSet on_base;
    for (const Piece& piece : of_base) on_base.Add(piece.face);
    const FacesOfEdge tool_edges = edges_of(of_tools);
    std::vector<bool> done(of_tools.size(), false);
    for (size_t start = 0; start < of_tools.size(); start++) {
      if (done[start] || on_base.Contains(of_tools[start].face)) continue;
      std::vector<int> block(1, static_cast<int>(start));
      done[start] = true;
      int found = -2;
      for (size_t k = 0; k < block.size(); k++) {
        const TopoDS_Face face = TopoDS::Face(of_tools[block[k]].face);
        for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
          const TopoDS_Edge& edge = TopoDS::Edge(e.Current());
          if (BRep_Tool::Degenerated(edge)) continue;
          const std::vector<int>* on = base_edges.Seek(edge);
          if (on == nullptr) {
            for (const int next : tool_edges.FindFromKey(edge)) {
              if (done[next] || on_base.Contains(of_tools[next].face)) continue;
              done[next] = true;
              block.push_back(next);
            }
            continue;
          }
          if (found != -2 || on->size() != 2 || edge.Orientation() == TopAbs_INTERNAL) continue;
          const Piece& one = of_base[on->front()];
          const Piece& two = of_base[on->back()];
          const int solid = base_shells_[one.shell].solid;
          if (solid != base_shells_[two.shell].solid) continue;
          const int inside = BOPTools_AlgoTools::IsInternalFace(face, edge, TopoDS::Face(one.face),
                                                                TopoDS::Face(two.face), myContext);
          if (inside != 2) found = inside == 1 ? solid : -1;
        }
      }
      if (found == -2) found = solid_holding(TopoDS::Face(of_tools[start].face), base_edges);
      for (const int k : block) {
        of_tools[k].in_base = found >= 0;
        in_solid[k] = found;
      }
    }
  }

  int solid_holding(const TopoDS_Face& face, const FacesOfEdge& base_edges) {
    const Bnd_Box box = box_of(face);
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> avoid;
    for (int i = 1; i <= base_edges.Extent(); i++) avoid.Add(base_edges.FindKey(i));
    for (int s = 0; s < static_cast<int>(bases_.size()); s++) {
      if (bases_[s].box.IsOut(box)) continue;
      const TopAbs_State state = BOPTools_AlgoTools::ComputeState(face, TopoDS::Solid(bases_[s].solid),
                                                                  Precision::Confusion(), avoid, myContext);
      if (state == TopAbs_IN) return s;
    }
    return -1;
  }

  // Which pieces, of the base and of the tools, are inside a tool.
  void classify_against_tools(std::vector<Piece>& of_base, std::vector<Piece>& of_tools) {
    Shapes faces, solids;
    for (const Piece& piece : of_base) faces.Append(piece.face);
    if (tools_.size() > 1) {
      for (const Piece& piece : of_tools) faces.Append(piece.face);
    }
    if (faces.IsEmpty()) return;
    BRep_Builder builder;
    size_t k = 0;
    for (int t = 0; t < static_cast<int>(tools_.size()); t++) {
      TopoDS_Solid solid;
      builder.MakeSolid(solid);
      while (k < of_tools.size() && tool_shells_[of_tools[k].shell].solid == t) {
        const int from = of_tools[k].shell;
        TopoDS_Shell shell;
        builder.MakeShell(shell);
        for (; k < of_tools.size() && of_tools[k].shell == from; k++) builder.Add(shell, of_tools[k].face);
        shell.Closed(true);
        builder.Add(solid, shell);
      }
      solids.Append(solid);
    }
    NCollection_IndexedDataMap<TopoDS_Shape, Shapes, TopTools_ShapeMapHasher> inside;
    const NCollection_DataMap<TopoDS_Shape, Bnd_Box, TopTools_ShapeMapHasher> no_boxes;
    const NCollection_DataMap<TopoDS_Shape, Shapes, TopTools_ShapeMapHasher> no_faces;
    BOPAlgo_Tools::ClassifyFaces(faces, solids, true, myContext, inside, no_boxes, no_faces);
    ShapeSet in;
    for (int i = 1; i <= inside.Extent(); i++) {
      for (const TopoDS_Shape& face : inside(i)) in.Add(face);
    }
    if (in.IsEmpty()) return;
    for (Piece& piece : of_base) piece.in_tool = in.Contains(piece.face);
    for (Piece& piece : of_tools) piece.in_tool = in.Contains(piece.face);
  }

  // Keep the pieces the operation keeps, and close the solids up with them.
  bool assemble() {
    std::vector<Piece> of_base, of_tools;
    for (int i = 0; i < static_cast<int>(base_faces_.size()); i++) {
      if (base_faces_[i].in_reach) pieces_of(base_faces_, i, of_base);
    }
    for (int i = 0; i < static_cast<int>(tool_faces_.size()); i++) pieces_of(tool_faces_, i, of_tools);
    const FacesOfEdge base_edges = edges_of(of_base);
    std::vector<int> in_solid;
    classify_against_base(of_tools, of_base, base_edges, in_solid);
    classify_against_tools(of_base, of_tools);

    // The tool pieces lying on each face, a piece of the base's among them or not.
    NCollection_DataMap<TopoDS_Shape, std::vector<int>, TopTools_ShapeMapHasher> lying_on;
    for (int i = 0; i < static_cast<int>(of_tools.size()); i++) {
      if (!lying_on.IsBound(of_tools[i].face)) lying_on.Bind(of_tools[i].face, std::vector<int>());
      lying_on.ChangeFind(of_tools[i].face).push_back(i);
    }

    std::vector<Kept> kept;
    const bool fuse = operation_ == BOPAlgo_FUSE, cut = operation_ == BOPAlgo_CUT, common = operation_ == BOPAlgo_COMMON;
    if (!fuse && !cut && !common) return false;
    // In the order the base has them, which must not tell how far the tools reached.
    size_t next = 0;
    const auto keep_up_to = [&](size_t end) {
      for (; next < end; next++) {
        const Part& face = base_faces_[next];
        if (!common && !face.in_reach) kept.push_back({face.face, face.shell, false, true, false});
      }
    };
    ShapeSet of_the_base;
    for (const Piece& piece : of_base) {
      keep_up_to(piece.of);
      if (!of_the_base.Add(piece.face)) return false;
      const std::vector<int>* on = lying_on.Seek(piece.face);
      if (on != nullptr && on->size() > 1) return false;
      bool keep = piece.in_tool == common;
      if (on != nullptr && !piece.in_tool) {
        const bool same_side = of_tools[on->front()].face.Orientation() == piece.face.Orientation();
        keep = cut ? !same_side : same_side;
      }
      if (keep) kept.push_back({piece.face, piece.shell, false, piece.whole});
      else if (!intersects_) dropped_.Add(piece.face);
    }
    keep_up_to(base_faces_.size());
    for (int i = 0; i < static_cast<int>(of_tools.size()); i++) {
      const Piece& piece = of_tools[i];
      const std::vector<int>& on = lying_on.Find(piece.face);
      bool keep = !of_the_base.Contains(piece.face) && !piece.in_tool && piece.in_base != fuse;
      // Two tools' faces on one another bound their union once, or not at all.
      if (keep && on.size() > 1) {
        if (on.size() > 2) return false;
        keep = on.front() == i && of_tools[on.back()].face.Orientation() == piece.face.Orientation();
      }
      if (keep) kept.push_back({cut ? piece.face.Reversed() : piece.face, piece.shell, true, piece.whole});
      else if (!intersects_) dropped_.Add(piece.face);
    }

    std::vector<int> hollowed(tools_.size(), -1);
    for (size_t i = 0; i < of_tools.size(); i++) hollowed[tool_shells_[of_tools[i].shell].solid] = in_solid[i];

    TopoDS_Compound result;
    BRep_Builder builder;
    builder.MakeCompound(result);
    switch (common ? Closing::Unsure : close_up(kept, hollowed, result)) {
      case Closing::Done: break;
      case Closing::Open: return false;
      case Closing::Unsure:
        builder.MakeCompound(result);
        if (!solids_from(kept, result)) return false;
        break;
    }

    if (intersects_) {
      TopoDS_Compound changed;
      builder.MakeCompound(changed);
      for (const Kept& face : kept) {
        if (face.reached) builder.Add(changed, face.face);
      }
      myShape = changed;
      const Message_ProgressRange range;
      PrepareHistory(range);
      PostTreat(range);
    }
    myShape = result;
    return true;
  }

  enum class Closing { Done, Unsure, Open };

  // Put the kept faces back into solids by what each shell was before.
  //
  // Faces that meet along edges make a shell. While every shell of the base is
  // still one shell, a shell that has faces of an outer one is outer and one
  // that has faces of a void is a void, so nothing needs classifying. Unsure
  // where a shell came apart, or an outer one met a void in a union, or the
  // faces do not meet two by two.
  Closing close_up(const std::vector<Kept>& kept, const std::vector<int>& hollowed, TopoDS_Compound& result) {
    const int count = static_cast<int>(kept.size());
    std::vector<int> parent(count);
    std::iota(parent.begin(), parent.end(), 0);
    const auto root = [&parent](int at) {
      while (parent[at] != at) at = parent[at] = parent[parent[at]];
      return at;
    };
    struct Use {
      int face;
      TopAbs_Orientation side;
      bool paired;
    };
    const occ::handle<NCollection_IncAllocator> arena = new NCollection_IncAllocator;
    NCollection_DataMap<TopoDS_Shape, Use, TopTools_ShapeMapHasher> uses(count * 3 + 1, arena);
    int open = 0;
    bool plain = true;
    for (int i = 0; i < count; i++) {
      for (TopoDS_Iterator w(kept[i].face); w.More(); w.Next()) {
        if (w.Value().ShapeType() != TopAbs_WIRE) continue;
        for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
          const TopoDS_Edge& edge = TopoDS::Edge(e.Value());
          if (BRep_Tool::Degenerated(edge)) continue;
          const TopAbs_Orientation side = edge.Orientation();
          if (side != TopAbs_FORWARD && side != TopAbs_REVERSED) {
            plain = false;
            continue;
          }
          Use* use = uses.ChangeSeek(edge);
          if (use == nullptr) {
            uses.Bind(edge, Use{i, side, false});
            open++;
            continue;
          }
          if (use->paired || use->side == side) plain = false;
          if (!use->paired) open--;
          use->paired = true;
          parent[root(i)] = root(use->face);
        }
      }
    }
    if (open > 0) return Closing::Open;
    if (!plain) return Closing::Unsure;

    struct Skin {
      std::vector<int> faces;
      std::vector<int> shells;
      int tool = -1;
      bool mixed = false;
      bool whole = true;
    };
    std::vector<Skin> skins;
    std::vector<int> skin_of(count, -1);
    std::vector<int> skin_of_shell(base_shells_.size(), -1);
    for (int i = 0; i < count; i++) {
      const int at = root(i);
      if (skin_of[at] < 0) {
        skin_of[at] = static_cast<int>(skins.size());
        skins.push_back(Skin());
      }
      const int s = skin_of[at];
      Skin& skin = skins[s];
      skin.faces.push_back(i);
      skin.whole = skin.whole && kept[i].whole;
      if (kept[i].of_tool) {
        const int tool = tool_shells_[kept[i].shell].solid;
        skin.mixed = skin.mixed || (skin.tool >= 0 && skin.tool != tool);
        skin.tool = tool;
        continue;
      }
      int& placed = skin_of_shell[kept[i].shell];
      if (placed < 0) {
        placed = s;
        skin.shells.push_back(kept[i].shell);
      } else if (placed != s) {
        return Closing::Unsure;
      }
    }

    BRep_Builder builder;
    const auto shell_of = [&](const Skin& skin) {
      if (skin.whole && skin.tool < 0 && skin.shells.size() == 1 &&
          static_cast<int>(skin.faces.size()) == base_shells_[skin.shells[0]].faces) {
        return base_shells_[skin.shells[0]].shell;
      }
      TopoDS_Shell shell;
      builder.MakeShell(shell);
      for (const int i : skin.faces) builder.Add(shell, kept[i].face);
      shell.Closed(true);
      return TopoDS_Shape(shell);
    };

    // The base's solids one outer skin joined are one solid now.
    std::vector<int> joined(bases_.size());
    std::iota(joined.begin(), joined.end(), 0);
    const auto solid_now = [&joined](int at) {
      while (joined[at] != at) at = joined[at];
      return at;
    };
    std::vector<int> outer(bases_.size(), -1);
    std::vector<std::vector<TopoDS_Shape>> voids(bases_.size());
    std::vector<TopoDS_Shape> beside;
    for (int s = 0; s < static_cast<int>(skins.size()); s++) {
      const Skin& skin = skins[s];
      if (skin.shells.empty()) {
        const Solid& tool = tools_[skin.tool];
        if (skin.mixed || !skin.whole || tool.shells != 1) return Closing::Unsure;
        int faces = 0;
        for (const Shell& shell : tool_shells_) faces += shell.solid == skin.tool ? shell.faces : 0;
        if (static_cast<int>(skin.faces.size()) != faces) return Closing::Unsure;
        if (operation_ == BOPAlgo_FUSE) {
          beside.push_back(tool.solid);
        } else {
          if (hollowed[skin.tool] < 0) return Closing::Unsure;
          voids[hollowed[skin.tool]].push_back(shell_of(skin));
        }
        continue;
      }
      int outers = 0;
      const int first = base_shells_[skin.shells[0]].solid;
      for (const int shell : skin.shells) {
        outers += base_shells_[shell].outer;
        if (operation_ != BOPAlgo_FUSE && base_shells_[shell].solid != first) return Closing::Unsure;
      }
      if (outers == 0) {
        for (const int shell : skin.shells) {
          if (base_shells_[shell].solid != first) return Closing::Unsure;
        }
        voids[first].push_back(shell_of(skin));
        continue;
      }
      if (operation_ == BOPAlgo_FUSE && outers != static_cast<int>(skin.shells.size())) return Closing::Unsure;
      for (const int shell : skin.shells) {
        const int solid = base_shells_[shell].solid;
        outer[solid] = s;
        joined[solid_now(solid)] = solid_now(first);
      }
    }
    for (int b = 0; b < static_cast<int>(bases_.size()); b++) {
      const int now = solid_now(b);
      if (now != b) {
        outer[now] = outer[b];
        voids[now].insert(voids[now].end(), voids[b].begin(), voids[b].end());
      }
    }
    for (int b = 0; b < static_cast<int>(bases_.size()); b++) {
      if (solid_now(b) != b) continue;
      if (outer[b] < 0) {
        if (!voids[b].empty()) return Closing::Unsure;
        continue;
      }
      std::vector<TopoDS_Shape> shells(1, shell_of(skins[outer[b]]));
      shells.insert(shells.end(), voids[b].begin(), voids[b].end());
      builder.Add(result, solid_with(b, shells));
    }
    for (const TopoDS_Shape& solid : beside) builder.Add(result, solid);
    return Closing::Done;
  }

  // The base's solid itself where these are all the shells it had.
  TopoDS_Shape solid_with(int base, const std::vector<TopoDS_Shape>& shells) const {
    bool untouched = static_cast<int>(shells.size()) == bases_[base].shells;
    for (const TopoDS_Shape& shell : shells) {
      bool had = false;
      for (const Shell& before : base_shells_) had = had || (before.solid == base && before.shell.IsSame(shell));
      untouched = untouched && had;
    }
    if (untouched) return bases_[base].solid;
    BRep_Builder builder;
    TopoDS_Solid solid;
    builder.MakeSolid(solid);
    for (const TopoDS_Shape& shell : shells) builder.Add(solid, shell);
    return solid;
  }

  // The solids those faces bound, by the kernel's own search for them.
  bool solids_from(const std::vector<Kept>& kept, TopoDS_Compound& result) {
    if (kept.empty()) return true;
    Shapes faces;
    for (const Kept& face : kept) faces.Append(face.face);
    BOPAlgo_BuilderSolid search;
    search.SetShapes(faces);
    search.SetRunParallel(true);
    search.SetContext(myContext);
    search.SetAvoidInternalShapes(true);
    search.Perform();
    if (search.HasErrors()) return false;
    myReport->Merge(search.GetReport());
    size_t placed = 0;
    for (const TopoDS_Shape& solid : search.Areas()) {
      for (TopExp_Explorer f(solid, TopAbs_FACE); f.More(); f.Next()) placed++;
      BRep_Builder().Add(result, solid);
    }
    return placed == kept.size();
  }

  BOPAlgo_Operation operation_;
  BOPAlgo_PaveFiller filler_;
  std::vector<Solid> bases_, tools_;
  std::vector<Shell> base_shells_, tool_shells_;
  std::vector<Part> base_faces_, tool_faces_;
  ShapeSet dropped_;
  bool intersects_ = false;
  bool assembled_ = false;
};
