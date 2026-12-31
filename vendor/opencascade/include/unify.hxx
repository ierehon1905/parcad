#pragma once

// Merging the faces and edges a boolean split along its imprints, with the
// history kept. Added for parcad; see PARCAD-CHANGES.md.

#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepTools_History.hxx>
#include <BRepTools_ReShape.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Geom_Curve.hxx>
#include <Geom_Surface.hxx>
#include <NCollection_DataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <NCollection_Map.hxx>
#include <Precision.hxx>
#include <ShapeBuild_ReShape.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Shape.hxx>
#include <TopoDS_Shell.hxx>
#include <TopoDS_Solid.hxx>
#include <TopoDS_Wire.hxx>

#include <cmath>
#include <memory>
#include <vector>

// Two face representations BRepMesh cannot triangulate, rewritten without
// touching geometry, with what became of each face and edge in `history`.
//
// - INTERNAL edges: a union of two operands sharing one curved surface (a
//   sphere and its rotated copy) keeps the copy's seam imprinted on the result
//   face as an internal wire. It bounds no material, but BRepMesh meshes only
//   the region it cuts off: 4188.79 mm³ of sphere as a closed 727.70 mm³ piece.
// - No wires at all: UnifySameDomain welds two halves of a torus into a face
//   of the whole surface with no boundary, which BRepMesh skips entirely.
//   Rebuilt with the surface's natural bounds (its seams).
//
// Returns `shape` itself when neither occurs. See docs/GOTCHAS.md, "A correct
// solid can mesh as a closed fragment of itself". Added for parcad.
inline TopoDS_Shape parcad_tidy_faces(const TopoDS_Shape& shape, BRepTools_History& history) {
  BRepTools_ReShape reshape;
  BRep_Builder builder;
  bool changed = false;
  for (TopExp_Explorer f(shape, TopAbs_FACE); f.More(); f.Next()) {
    const TopoDS_Face face = TopoDS::Face(f.Current().Oriented(TopAbs_FORWARD));
    if (reshape.IsRecorded(face)) {
      continue;
    }
    if (!TopoDS_Iterator(face).More()) {
      Handle(Geom_Surface) surface = BRep_Tool::Surface(face);
      double u0 = 0.0, u1 = 0.0, v0 = 0.0, v1 = 0.0;
      surface->Bounds(u0, u1, v0, v1);
      if (Precision::IsInfinite(u0) || Precision::IsInfinite(u1) || Precision::IsInfinite(v0) ||
          Precision::IsInfinite(v1)) {
        continue;
      }
      BRepBuilderAPI_MakeFace bounded(surface, u0, u1, v0, v1, BRep_Tool::Tolerance(face));
      if (!bounded.IsDone()) {
        continue;
      }
      reshape.Replace(face, bounded.Face());
      history.AddModified(face, bounded.Face());
      changed = true;
      continue;
    }
    bool has_internal = false;
    for (TopExp_Explorer e(face, TopAbs_EDGE); e.More() && !has_internal; e.Next()) {
      TopAbs_Orientation o = e.Current().Orientation();
      has_internal = o == TopAbs_INTERNAL || o == TopAbs_EXTERNAL;
    }
    if (!has_internal) {
      continue;
    }
    TopoDS_Face rebuilt = TopoDS::Face(face.EmptyCopied());
    for (TopoDS_Iterator w(face); w.More(); w.Next()) {
      if (w.Value().ShapeType() != TopAbs_WIRE) {
        builder.Add(rebuilt, w.Value());
        continue;
      }
      TopoDS_Wire wire;
      builder.MakeWire(wire);
      bool kept = false;
      for (TopoDS_Iterator e(w.Value()); e.More(); e.Next()) {
        TopAbs_Orientation o = e.Value().Orientation();
        if (o == TopAbs_INTERNAL || o == TopAbs_EXTERNAL) {
          history.Remove(e.Value());
          continue;
        }
        builder.Add(wire, e.Value());
        kept = true;
      }
      if (kept) {
        wire.Orientation(w.Value().Orientation());
        wire.Closed(w.Value().Closed());
        builder.Add(rebuilt, wire);
      }
    }
    reshape.Replace(face, rebuilt);
    history.AddModified(face, rebuilt);
    changed = true;
  }
  return changed ? reshape.Apply(shape) : shape;
}

// The same-domain unify pass parcad runs after every boolean, with its
// history kept. Merging the coplanar faces a fuse leaves behind is what makes
// a union read as one part, and it is also where a named face used to vanish:
// the boolean's history stops at the boolean, and the merged face is new.
//
// ShapeUpgrade_UnifySameDomain maps and compares every face of what it is
// given, so a part built one feature at a time paid for all of it at every
// feature. Faces that went through here together have nothing left to merge
// with each other, and a boolean hands on the ones it did not split as they
// were. So with the boolean's inputs given to `settled`, only the faces around
// a corner where something new meets are looked at, and the rest is carried
// over; see `find_what_is_new`. The kernel's own algorithm does the merging
// either way.
class ParcadUnify {
 public:
  using ShapeSet = NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher>;

  explicit ParcadUnify(const TopoDS_Shape& shape) : shape_(shape) {}

  // An input of the boolean that made the shape. Its shells count where they
  // are results of this class themselves, which marks them Checked; the kernel
  // clears that mark when a shell is changed.
  void settled(const TopoDS_Shape& input) {
    for (TopExp_Explorer s(input, TopAbs_SHELL); s.More(); s.Next()) {
      if (!s.Current().Checked()) continue;
      settled_shells_++;
      for (TopoDS_Iterator f(s.Current()); f.More(); f.Next()) settled_.Bind(f.Value(), settled_shells_);
    }
  }

  void build() {
    const bool in_part = settled_shells_ > 0 && find_what_is_new();
    if (in_part && near_ == 0) {
      result_ = shape_;
      history_ = new BRepTools_History();
      return;
    }
    if (!in_part || !merge_part()) merge_whole();
    for (TopExp_Explorer s(result_, TopAbs_SHELL); s.More(); s.Next()) s.Current().TShape()->Checked(true);
  }

  const TopoDS_Shape& result() const { return result_; }

  std::unique_ptr<std::vector<TopoDS_Shape>> modified(const TopoDS_Shape& original) const {
    const NCollection_List<TopoDS_Shape>& list = history_->Modified(original);
    return std::unique_ptr<std::vector<TopoDS_Shape>>(new std::vector<TopoDS_Shape>(list.begin(), list.end()));
  }

  bool is_deleted(const TopoDS_Shape& original) const { return history_->IsRemoved(original); }

 private:
  static constexpr int kMixed = -1;

  struct FaceAt {
    TopoDS_Shape face;
    int shell = 0;
    std::vector<int> corners;
    bool beside_mixed = false;
  };

  // A corner is new when the faces meeting at it did not all come out of one
  // merged shell: one of them was split or made by the boolean, or two shells
  // meet there; and when a face that met there is gone. Faces and edges can
  // only have become mergeable at such a corner, so the faces around every new
  // one are what there is to look at.
  // False where the shape is not plain solids, or all of it is new.
  bool find_what_is_new() {
    std::vector<int> group;
    ShapeSet seen;
    if (!collect(shape_, false)) return false;
    group.assign(corners_.Extent() + 1, 0);
    for (FaceAt& at : faces_) {
      if (!seen.Add(at.face)) return false;
      const int* from = settled_.Seek(at.face);
      const int of = from != nullptr ? *from : kMixed;
      // A face with no corner, such as a whole torus, meets nothing it could merge with unless it is new.
      if (at.corners.empty()) at.beside_mixed = of == kMixed;
      for (const int c : at.corners) group[c] = group[c] == 0 || group[c] == of ? of : kMixed;
    }
    for (NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher>::Iterator f(settled_); f.More(); f.Next()) {
      if (seen.Contains(f.Key())) continue;
      for (TopExp_Explorer v(f.Key(), TopAbs_VERTEX); v.More(); v.Next()) {
        const int c = corners_.FindIndex(v.Current());
        if (c > 0) group[c] = kMixed;
      }
    }
    BRep_Builder builder;
    TopoDS_Compound around;
    builder.MakeCompound(around);
    TopoDS_Shell shell;
    int in = -1;
    for (FaceAt& at : faces_) {
      for (const int c : at.corners) at.beside_mixed = at.beside_mixed || group[c] == kMixed;
      if (!at.beside_mixed) continue;
      near_++;
      if (at.shell != in) {
        if (in >= 0) builder.Add(around, shell);
        builder.MakeShell(shell);
        in = at.shell;
      }
      builder.Add(shell, at.face);
    }
    if (in >= 0) builder.Add(around, shell);
    if (near_ == faces_.size()) return false;
    corner_is_new_.assign(group.size(), false);
    for (size_t c = 1; c < group.size(); c++) corner_is_new_[c] = group[c] == kMixed;
    around_ = around;
    return true;
  }

  // Every face of every shell of `shape`, which may hold nothing but solids.
  bool collect(const TopoDS_Shape& shape, bool in_solid) {
    for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
      const TopoDS_Shape& sub = it.Value();
      switch (sub.ShapeType()) {
        case TopAbs_COMPOUND:
        case TopAbs_SOLID:
          if (in_solid || !collect(sub, sub.ShapeType() == TopAbs_SOLID)) return false;
          break;
        case TopAbs_SHELL:
          if (!in_solid && shape.ShapeType() != TopAbs_SOLID) return false;
          shells_++;
          for (TopoDS_Iterator f(sub); f.More(); f.Next()) {
            FaceAt at;
            at.face = f.Value();
            at.shell = shells_;
            for (TopExp_Explorer v(at.face, TopAbs_VERTEX); v.More(); v.Next()) {
              at.corners.push_back(corners_.Add(v.Current()));
            }
            faces_.push_back(at);
          }
          break;
        default: return false;
      }
    }
    return true;
  }

  // The faces are made plain before the merge too: an edge imprinted inside a
  // face counts as one more face at that edge, and the two on its other side
  // stayed apart until the next boolean, when it was gone.
  static occ::handle<BRepTools_History> merge(const TopoDS_Shape& shape, const ShapeSet& kept, TopoDS_Shape& result) {
    occ::handle<BRepTools_History> history = new BRepTools_History();
    ShapeUpgrade_UnifySameDomain unify(parcad_tidy_faces(shape, *history), true, true, true);
    unify.AllowInternalEdges(false);
    unify.SetLinearTolerance(1.0e-4);
    unify.SetAngularTolerance(1.0e-4);
    unify.KeepShapes(kept);
    unify.Build();
    BRepTools_History tidied;
    result = parcad_tidy_faces(unify.Shape(), tidied);
    history->Merge(unify.History());
    history->Merge(tidied);
    return history;
  }

  void merge_whole() { history_ = merge(shape_, ShapeSet(), result_); }

  // Merge `around_`, whose rim is where the rest of the shape goes on, and
  // close the shells again with what became of it. False where the rim did not
  // come back as it was, so that the rest no longer fits it.
  bool merge_part() {
    TopoDS_Shape merged;
    history_ = merge(around_, rim(), merged);

    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> made;
    TopExp::MapShapes(merged, TopAbs_FACE, made);

    // The kernel puts copies of the corners at the ends of an edge it joins,
    // and the faces beyond the rim have to stand on the same ones.
    std::vector<bool> moved(corner_is_new_.size(), false);
    ShapeBuild_ReShape beyond;
    ShapeSet gone;
    bool any = false;
    for (const FaceAt& at : faces_) {
      if (!at.beside_mixed) continue;
      for (TopExp_Explorer e(at.face, TopAbs_EDGE); e.More(); e.Next()) {
        const TopoDS_Edge edge = TopoDS::Edge(e.Current().Oriented(TopAbs_FORWARD));
        bool inside = false;
        for (TopoDS_Iterator v(edge); v.More(); v.Next()) inside = inside || is_new(v.Value());
        if (inside) continue;
        for (TopoDS_Iterator v(edge); v.More(); v.Next()) {
          const TopoDS_Shape corner = v.Value().Oriented(TopAbs_FORWARD);
          const NCollection_List<TopoDS_Shape>& now = history_->Modified(corner);
          if (now.IsEmpty() || beyond.IsRecorded(corner)) continue;
          if (now.Extent() > 1) return false;
          beyond.Replace(corner, now.First().Oriented(TopAbs_FORWARD));
          moved[corners_.FindIndex(corner)] = any = true;
        }
        const NCollection_List<TopoDS_Shape>& now = history_->Modified(edge);
        const bool removed = history_->IsRemoved(edge);
        if ((now.IsEmpty() && !removed) || beyond.IsRecorded(edge) || gone.Contains(edge)) continue;
        for (TopoDS_Iterator v(edge); v.More(); v.Next()) moved[corners_.FindIndex(v.Value())] = any = true;
        if (removed || now.Extent() > 1 || !is_one_curve(edge, TopoDS::Edge(now.First()))) {
          gone.Add(edge);
        } else {
          beyond.Replace(edge, now.First().Oriented(TopAbs_FORWARD));
        }
      }
    }

    std::vector<TopoDS_Shell> shells(shells_ + 1);
    std::vector<bool> changed(shells_ + 1, false);
    BRep_Builder builder;
    for (TopoDS_Shell& shell : shells) builder.MakeShell(shell);
    ShapeSet placed;
    for (const FaceAt& at : faces_) {
      TopoDS_Shell& shell = shells[at.shell];
      if (at.beside_mixed) {
        changed[at.shell] = true;
        const NCollection_List<TopoDS_Shape>& images = history_->Modified(at.face);
        if (images.IsEmpty()) {
          if (history_->IsRemoved(at.face)) continue;
          const int where = made.FindIndex(at.face);
          if (where == 0) return false;
          if (placed.Add(at.face)) builder.Add(shell, made(where));
        }
        for (const TopoDS_Shape& image : images) {
          const int where = made.FindIndex(image);
          if (where == 0) return false;
          if (placed.Add(image)) builder.Add(shell, made(where));
        }
        continue;
      }
      bool meets = false;
      for (const int c : at.corners) meets = meets || moved[c];
      if (!any || !meets) {
        builder.Add(shell, at.face);
        continue;
      }
      for (TopExp_Explorer e(at.face, TopAbs_EDGE); e.More(); e.Next()) {
        if (gone.Contains(e.Current())) return false;
      }
      const TopoDS_Shape face = beyond.Apply(at.face);
      if (face.IsNull() || face.ShapeType() != TopAbs_FACE) return false;
      builder.Add(shell, face);
      if (face.IsSame(at.face)) continue;
      changed[at.shell] = true;
      history_->AddModified(at.face, face);
      for (TopExp_Explorer e(at.face, TopAbs_EDGE); e.More(); e.Next()) {
        const TopoDS_Shape edge = beyond.Apply(e.Current());
        if (edge.IsSame(e.Current()) || !history_->Modified(e.Current()).IsEmpty()) continue;
        history_->AddModified(e.Current(), edge);
      }
    }
    if (placed.Extent() != made.Extent()) return false;
    int next = 0;
    result_ = rebuilt(shape_, shells, changed, next);
    return true;
  }

  // Joins to nothing that is not here: a corner beyond which there is more of
  // the shape, and an edge that more faces use than the two in sight.
  ShapeSet rim() const {
    ShapeSet kept, ours;
    for (int c = 1; c <= corners_.Extent(); c++) {
      if (!corner_is_new_[c]) kept.Add(corners_(c));
    }
    for (const FaceAt& at : faces_) {
      if (!at.beside_mixed) continue;
      for (TopExp_Explorer e(at.face, TopAbs_EDGE); e.More(); e.Next()) ours.Add(e.Current());
    }
    for (const FaceAt& at : faces_) {
      if (at.beside_mixed) continue;
      for (TopExp_Explorer e(at.face, TopAbs_EDGE); e.More(); e.Next()) {
        if (ours.Contains(e.Current())) kept.Add(e.Current());
      }
    }
    return kept;
  }

  bool is_new(const TopoDS_Shape& corner) const {
    const int at = corners_.FindIndex(corner);
    return at > 0 && corner_is_new_[at];
  }

  static bool is_one_curve(const TopoDS_Edge& one, const TopoDS_Edge& two) {
    double from_one = 0., to_one = 0., from_two = 0., to_two = 0.;
    TopLoc_Location at_one, at_two;
    const occ::handle<Geom_Curve>& curve_one = BRep_Tool::Curve(one, at_one, from_one, to_one);
    const occ::handle<Geom_Curve>& curve_two = BRep_Tool::Curve(two, at_two, from_two, to_two);
    return curve_one == curve_two && at_one == at_two && from_one == from_two && to_one == to_two;
  }

  // `shape` with the shells that changed put in place of the ones it had.
  static TopoDS_Shape rebuilt(const TopoDS_Shape& shape, const std::vector<TopoDS_Shell>& shells,
                              const std::vector<bool>& changed, int& next) {
    if (shape.ShapeType() == TopAbs_SHELL) {
      next++;
      if (!changed[next]) return shape;
      shells[next].TShape()->Closed(true);
      return shells[next];
    }
    std::vector<TopoDS_Shape> subs;
    bool any = false;
    for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
      subs.push_back(rebuilt(it.Value(), shells, changed, next));
      any = any || !subs.back().IsSame(it.Value());
    }
    if (!any) return shape;
    BRep_Builder builder;
    TopoDS_Compound compound;
    TopoDS_Solid solid;
    const bool is_solid = shape.ShapeType() == TopAbs_SOLID;
    if (is_solid) builder.MakeSolid(solid);
    else builder.MakeCompound(compound);
    TopoDS_Shape to = is_solid ? TopoDS_Shape(solid) : TopoDS_Shape(compound);
    for (const TopoDS_Shape& sub : subs) builder.Add(to, sub);
    return to;
  }

  TopoDS_Shape shape_, around_, result_;
  occ::handle<BRepTools_History> history_;

  // Which merged shell, by number from 1, each face came out of.
  NCollection_DataMap<TopoDS_Shape, int, TopTools_ShapeMapHasher> settled_;
  int settled_shells_ = 0;

  std::vector<FaceAt> faces_;
  int shells_ = 0;
  NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> corners_;
  std::vector<bool> corner_is_new_;
  size_t near_ = 0;
};
