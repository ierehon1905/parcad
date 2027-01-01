#!/usr/bin/env python3
"""The decisions release.yml leaves to scripts, against what GitHub has really answered.

records.json holds jobs of past runs as GitHub's API gave them, their steps cut to one."""

import contextlib
import io
import json
import os
import pathlib
import subprocess
import tempfile
import unittest

import deployed
import geometry
import kept
import plan
import retry
import server

# A commit hook hands down GIT_DIR and the like, and git would then work on this
# repository wherever a test sends it.
for name in [name for name in os.environ if name.startswith("GIT_")]:
    del os.environ[name]

RECORDS = json.loads((pathlib.Path(__file__).parent / "records.json").read_text())


class Plan(unittest.TestCase):
    def test_what_starts_a_run_decides_how_far_it_goes(self):
        self.assertEqual(plan.stage("push", "refs/heads/main", tagged=False), "build")
        self.assertEqual(plan.stage("push", "refs/heads/main", tagged=True), "nothing")
        self.assertEqual(plan.stage("push", "refs/tags/v0.0.79", tagged=True), "release")
        self.assertEqual(plan.stage("workflow_dispatch", "refs/heads/main", tagged=True), "rehearsal")
        # By hand on a tag, as well: only pushing one releases it.
        self.assertEqual(plan.stage("workflow_dispatch", "refs/tags/v0.0.79", tagged=True), "rehearsal")

    def test_a_tag_needs_its_own_version_and_its_notes(self):
        with tempfile.TemporaryDirectory() as made:
            root = pathlib.Path(made)
            (root / "packaging/notes").mkdir(parents=True)
            self.assertIn("0.0.78", plan.refusal("v0.0.79", "0.0.78", root))
            self.assertIn("packaging/notes/0.0.79.md", plan.refusal("v0.0.79", "0.0.79", root))
            plan.release_notes("0.0.79", root).write_text(" \n")
            self.assertIn("empty", plan.refusal("v0.0.79", "0.0.79", root))
            plan.release_notes("0.0.79", root).write_text("### New in 0.0.79\n")
            self.assertIsNone(plan.refusal("v0.0.79", "0.0.79", root))

    def test_published_is_told_from_not_known(self):
        def answers(code, stderr=""):
            return lambda *args, **kept: subprocess.CompletedProcess(args, code, "", stderr)

        self.assertTrue(plan.published("o/r", "v1", answers(0)))
        self.assertFalse(plan.published("o/r", "v1", answers(1, "gh: Not Found (HTTP 404)")))
        with self.assertRaises(SystemExit):
            plan.published("o/r", "v1", answers(1, "gh: Bad Gateway (HTTP 502)"))

    def artifact(self, run, **changes):
        of = {"id": run, "head_sha": "abc", "head_repository_id": 1, "repository_id": 1}
        made = {"created_at": f"2026-12-25T{run:02}:00:00Z", "expired": False, "workflow_run": of}
        of.update({key: value for key, value in changes.items() if key in of})
        made.update({key: value for key, value in changes.items() if key in made})
        return made

    def test_only_this_commits_own_build_is_taken(self):
        ours = lambda run: ".github/workflows/release.yml"
        self.assertEqual(plan.built([self.artifact(1), self.artifact(2)], "abc", ours), "2")
        self.assertEqual(plan.built([], "abc", ours), "")
        for other in ({"head_sha": "def"}, {"expired": True}, {"head_repository_id": 2}):
            self.assertEqual(plan.built([self.artifact(1, **other)], "abc", ours), "", other)
        self.assertEqual(plan.built([self.artifact(1)], "abc", lambda run: ".github/workflows/ci.yml"), "")

    def test_a_run_of_main_is_waited_for_only_while_it_will_test_the_commit(self):
        run = {"id": 1, "path": plan.HOSTED, "head_sha": "abc", "event": "push", "status": "in_progress"}
        def looked(at, image=None):
            jobs = [{"name": "image", "conclusion": image, "steps": []}, {"name": "kernel", "conclusion": None, "steps": []}]
            jobs[1]["steps"] = [{"name": plan.LOOKS_FOR_A_TAG, "completed_at": at}]
            return lambda run: jobs

        early, late = looked("2026-12-26T10:00:12Z"), looked("2026-12-26T10:03:09Z")
        tagged = "2026-12-26T10:03:00Z"
        self.assertEqual(plan.underway([run], "abc", tagged, early), run)
        # Pushed with the tag, it finds the tag and tests nothing.
        self.assertIsNone(plan.underway([run], "abc", tagged, late))
        self.assertIsNone(plan.underway([run], "abc", tagged, looked(None)))
        # It saw the tag a moment before the tag's run was made, and waits for that run itself.
        self.assertIsNone(plan.underway([run], "abc", tagged, looked("2026-12-26T10:02:59Z", image="skipped")))
        # Between two of its jobs it is queued again; one that has not begun has looked for nothing yet.
        self.assertEqual(plan.underway([run | {"status": "queued"}], "abc", tagged, early), run | {"status": "queued"})
        self.assertIsNone(plan.underway([run | {"status": "queued"}], "abc", tagged, looked(None)))
        for other in ({"status": "completed"}, {"head_sha": "def"}, {"path": "ci.yml"}):
            self.assertIsNone(plan.underway([run | other], "abc", tagged, early), other)

    def test_the_step_it_reads_is_there(self):
        workflow = (plan.ROOT / plan.HOSTED).read_text()
        self.assertIn(f"- name: {plan.LOOKS_FOR_A_TAG}\n", workflow)
        self.assertIn("\n  image:\n", workflow)


class Geometry(unittest.TestCase):
    def test_what_the_corpus_can_depend_on_counts(self):
        for path in (
            "crates/parcad-core/src/graph.rs", "vendor/occt-sys/patches/0001-a.patch", "app/src/dsl/holes.ts",
            "app/src/glyphs.ts", "eval/cases/bracket.json", "examples/bracket.js", "crates/parcad-font/src/lib.rs", "tools/run.ts", "Cargo.lock",
            ".cargo/config.toml", "rust-toolchain.toml", "app/bun.lock", ".github/workflows/hosted.yml", "never/seen/before.rs",
        ):
            self.assertTrue(geometry.counts(path), path)
        for path in ("crates/parcad-host/src/mcp.rs", "app/src/ui/editor.tsx", "docs/GOTCHAS.md", "packaging/notes/0.0.79.md", "README.md"):
            self.assertFalse(geometry.counts(path), path)

    def test_the_browsers_kernel_counts_how_it_is_built_and_not_how_the_servers_is(self):
        for path in ("web/build-kernel.sh", "web/occt-emscripten.cmake", "crates/parcad-wasm/src/kernel.rs", ".github/workflows/web.yml", "crates/parcad-core/src/graph.rs"):
            self.assertTrue(geometry.counts(path, geometry.BROWSER), path)
        for path in ("web/README.md", "crates/parcad-wasm-host/src/main.rs", ".github/workflows/hosted.yml", "site/llms.ts"):
            self.assertFalse(geometry.counts(path, geometry.BROWSER), path)
        for how in (geometry.SERVER, geometry.BROWSER):
            for path in how:
                self.assertTrue((plan.ROOT / path).exists(), path)

    def test_a_release_alone_measures_nothing_again(self):
        of = lambda version: f'[workspace.package]\nversion = "{version}"\n[package]\nversion = "0.0.7"\n'
        self.assertEqual(geometry.without_version(of("0.0.79"), "0.0.79"), geometry.without_version(of("0.0.80"), "0.0.80"))
        self.assertIn('"0.0.7"', geometry.without_version(of("0.0.79"), "0.0.79"))
        self.assertEqual(geometry.version_of('[package]\nversion = "0.0.7"\n[workspace.package]\nedition = "2021"\nversion = "0.0.80"\n'), "0.0.80")
        self.assertEqual(geometry.version_of((plan.ROOT / "Cargo.toml").read_text()), plan.workspace_version())


class Kept(unittest.TestCase):
    def test_only_what_stayed_as_it_was_looks_old(self):
        with tempfile.TemporaryDirectory() as made:
            root = pathlib.Path(made)
            git = lambda *args: subprocess.run(["git", "-C", made, *args], check=True, capture_output=True)
            git("init", "-q")
            for name in ("a/same.rs", "a/edited.rs", "b/same.rs", "b/gone.rs"):
                (root / name).parent.mkdir(exist_ok=True)
                (root / name).write_text(name)
            git("add", "a", "b")
            kept.note(root, root / "target")
            (root / "a/edited.rs").write_text("edited")
            git("add", "a")
            git("rm", "-q", "-f", "b/gone.rs")
            self.assertEqual(kept.use(root, root / "target"), (2, 1))
            old = lambda name: (root / name).stat().st_mtime == kept.LONG_AGO[1]
            self.assertTrue(old("a/same.rs") and old("b/same.rs") and old("a"))
            self.assertFalse(old("a/edited.rs"), "cargo has to see an edit")
            self.assertFalse(old("b"), "a build script watching the folder has to see that a file is gone")

    def test_with_nothing_kept_everything_is_new(self):
        with tempfile.TemporaryDirectory() as made:
            subprocess.run(["git", "-C", made, "init", "-q"], check=True)
            self.assertEqual(kept.use(pathlib.Path(made), pathlib.Path(made, "target")), (0, 0))


class Server(unittest.TestCase):
    def watch(self, *readings):
        watch = server.Watch("0.0.79", kept_for=120, within=900)
        for now, version in readings:
            settled = watch.read(now, version)
            if settled:
                return settled
        return None

    def test_a_version_counts_once_it_has_stayed(self):
        self.assertIsNone(self.watch((0, "0.0.78"), (60, None), (65, "0.0.79"), (180, "0.0.79")))
        self.assertTrue(self.watch((0, "0.0.78"), (65, "0.0.79"), (185, "0.0.79"))[0])

    def test_going_back_is_a_failure(self):
        ok, why = self.watch((0, "0.0.78"), (65, "0.0.79"), (75, None), (90, "0.0.78"))
        self.assertFalse(ok)
        self.assertIn("went back to 0.0.78", why)

    def test_a_gap_is_neither(self):
        self.assertTrue(self.watch((0, "0.0.79"), (60, None), (125, "0.0.79"))[0])
        self.assertIsNone(self.watch((0, "0.0.79"), (125, None)))

    def test_nothing_coming_is_a_failure(self):
        self.assertIn("still runs 0.0.78", self.watch((0, "0.0.78"), (901, "0.0.78"))[1])

    def test_a_later_version_is_no_reason_to_wait(self):
        self.assertTrue(self.watch((0, "0.0.80"))[0])
        self.assertTrue(self.watch((0, "0.0.100"))[0])


class Deployed(unittest.TestCase):
    COUNTERS = "Count what people do on parcad.dev by the day, and never who"

    def commit(self, sha, title, parents=1):
        return {"sha": sha, "commit": {"message": f"{title}\n\nWhy."}, "parents": [{}] * parents}

    def test_what_a_deploy_would_undo_is_named(self):
        live = [self.commit("7e4f27f8bd39", self.COUNTERS)]
        new = [self.commit("e97543419", "0.0.79")]
        touched = lambda sha: ["eval/cases/a.json", "site/app/counts.ts"]
        self.assertEqual(deployed.undone(live, new, touched), [f"7e4f27f8 {self.COUNTERS}"])

    def test_a_commit_that_only_moves_a_test_undoes_nothing(self):
        live = [self.commit("e296cea20000", "Give the folding fan's case 600 s")]
        self.assertEqual(deployed.undone(live, [], lambda sha: ["eval/cases/folding-fan.json"]), [])

    def test_a_cherry_pick_is_carried_under_another_id(self):
        live = [self.commit("7e4f27f8bd39", self.COUNTERS), self.commit("aaaaaaaaaaaa", "Merge main", parents=2)]
        self.assertEqual(deployed.undone(live, [self.commit("33b3c1020000", self.COUNTERS)], None), [])

    def test_only_a_deploy_that_succeeded_is_live(self):
        states = {3: ["in_progress"], 2: ["failure", "in_progress"], 1: ["inactive", "success"]}
        listed = [{"id": number, "sha": f"sha{number}"} for number in states]
        self.assertEqual(deployed.live(listed, states.get), "sha1")
        self.assertIsNone(deployed.live(listed[:2], states.get))


class Retry(unittest.TestCase):
    def test_what_github_answered(self):
        for record, again in {
            "0.0.73, first attempt": True,
            "0.0.76": True,
            # Cancelled by hand while it ran.
            "0.0.73, third attempt": False,
            # No Mac came, and Linux and Windows failed at the geometry.
            "0.0.78, first trial": False,
            "0.0.61": False,
            "0.0.77": False,
        }.items():
            self.assertEqual(retry.decide(1, RECORDS[record])[0], again, record)

    def test_it_ends(self):
        jobs = RECORDS["0.0.76"]
        self.assertTrue(retry.decide(retry.ATTEMPTS - 1, jobs)[0])
        self.assertFalse(retry.decide(retry.ATTEMPTS, jobs)[0])

    def test_it_stays_with_the_run_until_nothing_is_missing(self):
        lost = subprocess.CalledProcessError(1, "gh", stderr="HTTP 502")

        class Fake:
            """Every second request fails; the first restart is carried out and fails all the same."""
            attempt = 1
            asked = 0

            def answer(self, value):
                self.asked += 1
                if self.asked % 2 == 0:
                    raise lost
                return value

            def state(self):
                return self.answer({"run_attempt": self.attempt, "status": "completed"})

            def overtaken(self, state):
                return self.answer(False)

            def jobs(self):
                return self.answer(RECORDS["0.0.76" if self.attempt < 3 else "0.0.77"])

            def again(self):
                self.attempt += 1
                if self.attempt == 2:
                    raise lost

        run = Fake()
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            retry.see_through(run, sleep=lambda seconds: None)
        self.assertEqual(run.attempt, 3)
        self.assertIn("no job is missing", said.getvalue())

    def test_a_request_that_keeps_failing_is_said(self):
        def never():
            raise subprocess.CalledProcessError(1, "gh", stderr="HTTP 403")

        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(subprocess.CalledProcessError):
            retry.patiently(never, sleep=lambda seconds: None)

    def test_a_push_overtaken_on_main_keeps_out_of_the_queue(self):
        self.assertFalse(retry.decide(1, RECORDS["0.0.76"], overtaken=True)[0])


if __name__ == "__main__":
    unittest.main()
