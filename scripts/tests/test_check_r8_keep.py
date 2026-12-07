import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import check_r8_keep as r  # noqa: E402

EXP = r.expectations()  # real names, derived from the project sources
B, E = EXP["bridge"], EXP["base"]

# ---------------------------------------------------------------------------------------------------------------
# REAL fragments, copied verbatim from the maintainer's report of the R8 9.3.16 output of CI run #6
# (the full artifacts were not readable by the author; everything else below is synthetic and says so).
# ---------------------------------------------------------------------------------------------------------------
REAL_MAPPING_BRIDGE_LINE = "com.dzekiwolf.wolfpaintdz.core.RustBridge -> com.dzekiwolf.wolfpaintdz.core.RustBridge:"
REAL_MAPPING_COMPOSE_LINE = (
    "androidx.compose.foundation.ClickableKt$clickable-O2vRcR0$$inlined$clickableWithIndicationIfNeeded$1 -> dh:"
)
REAL_SEEDS_FRAGMENT = """com.dzekiwolf.wolfpaintdz.core.RustBridge
com.dzekiwolf.wolfpaintdz.core.RustBridge: java.lang.String nativeVersion()
com.dzekiwolf.wolfpaintdz.core.RustBridge: void nativeInit(java.lang.String)
com.dzekiwolf.wolfpaintdz.core.RustBridge: long nativeCreateDocument(java.lang.String,int,int,int)
com.dzekiwolf.wolfpaintdz.core.RustBridge: long[] nativeOpenDocuments()
com.dzekiwolf.wolfpaintdz.core.RustBridge: long nativeAddLayer(long,java.lang.String)
com.dzekiwolf.wolfpaintdz.core.RustBridge: boolean nativeSetPixel(long,long,int,int,int)
"""


def sig(name):
    ret, params = EXP["natives"][name]
    return f"{ret} {name}({','.join(params)})"


def make_seeds(drop=(), ctor_style="<init>", extra=""):
    """Synthetic seeds.txt for the real names. `drop`: native method names to leave out."""
    lines = [B] + [f"{B}: {sig(n)}" for n in EXP["natives"] if n not in drop]
    lines += [E, f"{E}: {_ctor(E, ctor_style)}(java.lang.String)"]
    for cls in EXP["subclasses"]:
        lines += [cls, f"{cls}: {_ctor(cls, ctor_style)}(java.lang.String)"]
    return "\n".join(lines) + "\n" + extra


def _ctor(cls, style):
    return {"<init>": "<init>", "short": cls.rsplit(".", 1)[-1], "nested": cls.rsplit("$", 1)[-1], "void": "void <init>"}[style]


def make_mapping(bridge_members=None, bridge_line=REAL_MAPPING_BRIDGE_LINE, extra="", drop_class=None):
    """Synthetic mapping.txt: v2.2-style header, the REAL bridge header line, kept members as R8 writes them
    (only line-numbered/renamed ones), exception classes, Compose classes with `$` and `-`."""
    if bridge_members is None:
        bridge_members = ["    1:1:void <clinit>():12:12 -> <clinit>",
                          f"    {B} INSTANCE -> INSTANCE"]
    lines = ["# compiler: R8", "# compiler_version: 9.3.16", "# min_api: 26",
             '# {"id":"com.android.tools.r8.mapping","version":"2.2"}',
             bridge_line, *bridge_members,
             f"{E} -> {E}:"]
    lines += [f"{c} -> {c}:" for c in EXP["subclasses"] if c != drop_class]
    lines += [REAL_MAPPING_COMPOSE_LINE,
              "    int label -> a",
              "    1:3:void invoke-d-I3Yd8(androidx.compose.ui.Modifier,int):10:12 -> b",
              "androidx.compose.foundation.layout.RowKt$Row-VDPg8D4$$inlined$Foo$lambda$1 -> ei:",
              "    # {\"id\":\"sourceFile\",\"fileName\":\"Row.kt\"}",
              "com.dzekiwolf.wolfpaintdz.ui.gallery.GalleryViewModel -> m3.a:"]
    return "\n".join(lines) + "\n" + extra


USAGE_OK = """androidx.compose.material3.Unused
com.dzekiwolf.wolfpaintdz.core.DocumentInfo:
    int component3()
"""


def run(seeds=None, mapping=None, usage=USAGE_OK, seeds_default=True, mapping_default=True):
    d = Path(tempfile.mkdtemp())
    seeds = make_seeds() if (seeds is None and seeds_default) else seeds
    mapping = make_mapping() if (mapping is None and mapping_default) else mapping
    for name, text in (("seeds.txt", seeds), ("mapping.txt", mapping), ("usage.txt", usage)):
        if text is not None:
            (d / name).write_text(text)
    return r.check_dir(d, EXP)


def with_bridge_members(members):
    return make_mapping(bridge_members=members)


class RealFormatTests(unittest.TestCase):
    """Behaviour on the real R8 9.3.16 output as far as it is known."""

    def test_historical_real_seed_excerpt_is_preserved_in_its_fixture(self):
        # The excerpt predates the current drawing-session API and includes nativeSetPixel,
        # which is intentionally absent from today's RustBridge declarations.
        historical_fixture = (Path(__file__).resolve().parent / "fixtures" / "r8_real" / "seeds.txt")
        actual = set(historical_fixture.read_text(encoding="utf-8").splitlines())
        for line in REAL_SEEDS_FRAGMENT.splitlines():
            self.assertIn(line, actual)

    def test_real_bridge_header_line_is_parsed(self):
        class_map, members, problems = r.parse_mapping([REAL_MAPPING_BRIDGE_LINE], {B})
        self.assertEqual(class_map, {B: B})
        self.assertEqual((members[B], problems), ([], []))

    def test_real_compose_class_with_hyphen_and_dollars_is_a_valid_class_line(self):
        class_map, _, problems = r.parse_mapping([REAL_MAPPING_COMPOSE_LINE], {B})
        self.assertEqual(problems, [])
        self.assertEqual(class_map["androidx.compose.foundation.ClickableKt$clickable-O2vRcR0$$inlined$clickableWithIndicationIfNeeded$1"], "dh")

    def test_unrenamed_native_methods_missing_from_mapping_are_fine_when_seeds_keep_them(self):
        # the situation of the real run: RustBridge block present, most native methods not listed in mapping.txt
        self.assertEqual(run(), [])

    def test_real_seeds_fragment_alone_is_not_enough(self):
        errors = run(seeds=REAL_SEEDS_FRAGMENT)
        joined = "\n".join(errors)
        self.assertIn("nativeDocumentInfo", joined)  # not among the five quoted lines
        self.assertNotIn("native method com.dzekiwolf.wolfpaintdz.core.RustBridge.nativeInit ", joined)

    def test_mapping_with_header_comments_and_json_comment_lines(self):
        self.assertEqual(run(), [])

    def test_crlf_line_endings(self):
        self.assertEqual(run(seeds=make_seeds().replace("\n", "\r\n"), mapping=make_mapping().replace("\n", "\r\n")), [])


class ClassNameTests(unittest.TestCase):
    def test_dollar_hyphen_and_mixed_names_are_class_lines(self):
        for name in ("a.B$C", "a.b.C$d-e$$inlined$f$1", "a.b.Ünïcode$x-y", "x.y-z.W"):
            class_map, _, problems = r.parse_mapping([f"{name} -> q.r:"], set())
            self.assertEqual((class_map, problems), ({name: "q.r"}, []), name)

    def test_nested_exception_classes_are_checked_with_their_dollar_names(self):
        self.assertTrue(all("$" in c for c in EXP["subclasses"]))
        self.assertEqual(run(), [])
        errors = run(mapping=make_mapping(drop_class=EXP["subclasses"][0]))
        self.assertTrue(any(EXP["subclasses"][0] in e and "missing" in e for e in errors), errors)

    def test_nested_exception_class_renamed(self):
        cls = EXP["subclasses"][1]
        mapping = make_mapping().replace(f"{cls} -> {cls}:", f"{cls} -> a.b:")
        errors = run(mapping=mapping)
        self.assertTrue(any(cls in e and "renamed to a.b" in e for e in errors), errors)

    def test_large_mapping_is_fast(self):
        extra = "".join(f"androidx.compose.Foo{i}$bar-{i:x}$$inlined$x$1 -> a{i}:\n    int f -> a\n" for i in range(60000))
        start = time.time()
        self.assertEqual(run(mapping=make_mapping(extra=extra)), [])
        self.assertLess(time.time() - start, 10)


class RenamingTests(unittest.TestCase):
    def assertError(self, errors, *needles):
        self.assertTrue(errors, "expected an error, check returned success")
        joined = "\n".join(errors)
        for n in needles:
            self.assertIn(n, joined)

    def test_native_method_renamed_by_r8(self):
        errors = run(mapping=with_bridge_members([f"    {sig('nativeInit')} -> a"]))
        self.assertError(errors, "nativeInit", "renamed to a")

    def test_each_native_method_is_checked_individually(self):
        for name in EXP["natives"]:
            errors = run(mapping=with_bridge_members([f"    {sig(name)} -> z"]))
            self.assertError(errors, name, "renamed to z")

    def test_unchanged_explicit_entries_are_accepted(self):
        members = [f"    {sig(n)} -> {n}" for n in EXP["natives"]]
        self.assertEqual(run(mapping=with_bridge_members(members)), [])

    def test_entry_with_line_numbers_and_unchanged_name_is_accepted(self):
        self.assertEqual(run(mapping=with_bridge_members([f"    1:2:{sig('nativeVersion')}:5:6 -> nativeVersion"])), [])

    def test_explicit_entry_with_wrong_signature(self):
        errors = run(mapping=with_bridge_members(["    void nativeInit(int) -> nativeInit"]))
        self.assertError(errors, "nativeInit", "signature")

    def test_all_methods_renamed_while_the_class_is_kept(self):
        members = [f"    {sig(n)} -> {chr(97 + i)}" for i, n in enumerate(EXP["natives"])]
        errors = run(mapping=with_bridge_members(members))
        self.assertEqual(len([e for e in errors if "renamed to" in e]), len(EXP["natives"]), errors)

    def test_renamed_bridge_class_fails(self):
        errors = run(mapping=make_mapping(bridge_line=f"{B} -> a.b:"))
        self.assertError(errors, "renamed to a.b")

    def test_bridge_class_missing_from_mapping(self):
        mapping = make_mapping().replace(REAL_MAPPING_BRIDGE_LINE + "\n", "")
        self.assertError(run(mapping=mapping), "RustBridge is missing")

    def test_removed_exception_subclass_fails(self):
        self.assertError(run(mapping=make_mapping(drop_class=EXP["subclasses"][-1])), "missing")

    def test_renamed_base_exception_class_fails(self):
        mapping = make_mapping().replace(f"{E} -> {E}:", f"{E} -> a:")
        self.assertError(run(mapping=mapping), "renamed to a")


class SeedsTests(unittest.TestCase):
    def assertError(self, errors, *needles):
        self.assertTrue(errors, "expected an error, check returned success")
        joined = "\n".join(errors)
        for n in needles:
            self.assertIn(n, joined)

    def test_required_native_method_missing_from_seeds(self):
        for name in EXP["natives"]:
            self.assertError(run(seeds=make_seeds(drop=(name,))), "seeds.txt", name, "is not kept")

    def test_error_shows_the_expected_line_for_comparison(self):
        errors = run(seeds=make_seeds(drop=("nativeVersion",)))
        self.assertError(errors, "expected the line", f"{B}: java.lang.String nativeVersion()")

    def test_seed_with_wrong_signature_is_not_accepted(self):
        seeds = make_seeds().replace("void nativeInit(java.lang.String)", "void nativeInit(int)")
        self.assertError(run(seeds=seeds), "nativeInit")

    def test_truncated_seed_line(self):
        seeds = make_seeds().replace("void nativeInit(java.lang.String)", "void nativeInit(java.lang.String")
        self.assertError(run(seeds=seeds), "nativeInit")

    def test_seed_without_signature(self):
        seeds = make_seeds().replace(f"{B}: void nativeInit(java.lang.String)", f"{B}: nativeInit")
        self.assertError(run(seeds=seeds), "nativeInit")

    def test_seed_of_a_different_class_is_not_accepted(self):
        seeds = make_seeds().replace(f"{B}: void nativeInit", "other.Bridge: void nativeInit")
        self.assertError(run(seeds=seeds), "nativeInit")

    def test_garbage_seeds_file(self):
        self.assertError(run(seeds="\x00\x01 not a seeds file\n???\n"), "is not kept")

    def test_empty_seeds_file(self):
        self.assertError(run(seeds=""), "seeds.txt is empty")
        self.assertError(run(seeds="\n\n"), "seeds.txt is empty")

    def test_exception_constructor_not_kept(self):
        cls = EXP["subclasses"][2]
        seeds = make_seeds().replace(f"{cls}: <init>(java.lang.String)\n", "")
        self.assertError(run(seeds=seeds), cls, "constructor")

    def test_base_exception_not_kept(self):
        seeds = "\n".join(l for l in make_seeds().splitlines() if not l.startswith(E + ":") and l != E)
        self.assertError(run(seeds=seeds + "\n"), f"{E} is not kept")

    def test_constructor_may_be_printed_in_any_known_style(self):
        for style in ("<init>", "short", "nested", "void"):
            self.assertEqual(run(seeds=make_seeds(ctor_style=style)), [], style)

    def test_constructor_with_other_parameters_is_not_accepted(self):
        cls = EXP["subclasses"][0]
        seeds = make_seeds().replace(f"{cls}: <init>(java.lang.String)", f"{cls}: <init>(int)")
        self.assertError(run(seeds=seeds), cls)


class CorruptMappingTests(unittest.TestCase):
    def assertError(self, errors, *needles):
        self.assertTrue(errors, "expected an error, check returned success")
        joined = "\n".join(errors)
        for n in needles:
            self.assertIn(n, joined)

    def test_truncated_class_header_without_colon(self):
        mapping = make_mapping(bridge_line=REAL_MAPPING_BRIDGE_LINE.rstrip(":"))
        self.assertError(run(mapping=mapping), "neither a class header nor a comment", "RustBridge is missing")

    def test_class_line_without_arrow(self):
        mapping = make_mapping(bridge_line=f"{B} => {B}:")
        self.assertError(run(mapping=mapping), "neither a class header nor a comment")

    def test_garbage_line_between_class_blocks(self):
        mapping = make_mapping(extra="this is not a mapping line\n")
        self.assertError(run(mapping=mapping), "neither a class header nor a comment")

    def test_member_line_before_any_class(self):
        mapping = "    void nativeInit(java.lang.String) -> nativeInit\n" + make_mapping()
        self.assertError(run(mapping=mapping), "member line outside any class block")

    def test_unrecognized_line_inside_the_bridge_block(self):
        errors = run(mapping=with_bridge_members(["    nativeVersion ==> nativeVersion"]))
        self.assertError(errors, "unrecognized member line", "RustBridge block")

    def test_binary_garbage(self):
        self.assertError(run(mapping="\x00\x01\x02\xff garbage\n"), "neither a class header nor a comment")

    def test_only_comments(self):
        self.assertError(run(mapping="# only a comment\n"), "no class blocks")

    def test_empty_mapping(self):
        self.assertError(run(mapping=""), "mapping.txt is empty")

    def test_mapping_with_only_other_classes(self):
        self.assertError(run(mapping="p.ui.Other -> a.a:\n    int count -> a\n"), "missing")

    def test_odd_lines_of_unrelated_classes_are_tolerated(self):
        mapping = make_mapping().replace("    int label -> a\n", "    some odd line R8 may write -> x -> y\n")
        self.assertEqual(run(mapping=mapping), [])


class FilesAndUsageTests(unittest.TestCase):
    def assertError(self, errors, *needles):
        self.assertTrue(errors, "expected an error, check returned success")
        joined = "\n".join(errors)
        for n in needles:
            self.assertIn(n, joined)

    def test_missing_seeds_and_mapping_fail_closed(self):
        d = Path(tempfile.mkdtemp())
        self.assertEqual(len(r.check_dir(d, EXP)), 2)
        self.assertTrue(run(seeds=None, seeds_default=False))
        self.assertTrue(run(mapping=None, mapping_default=False))

    def test_usage_is_optional(self):
        self.assertEqual(run(usage=None), [])

    def test_usage_lists_removed_bridge_class(self):
        self.assertError(run(usage=USAGE_OK + f"{B}\n"), "removed entirely")

    def test_usage_lists_removed_native_method(self):
        self.assertError(run(usage=f"{B}:\n    void nativeInit(java.lang.String)\n"), "nativeInit", "removed")

    def test_usage_lists_removed_exception_class(self):
        self.assertError(run(usage=USAGE_OK + f"{EXP['subclasses'][0]}\n"), "removed entirely")

    def test_usage_with_hyphenated_classes_is_fine(self):
        self.assertEqual(run(usage=USAGE_OK + "androidx.compose.Foo$bar-O2vRcR0$$inlined$x$1\n"), [])

    def test_expectations_come_from_the_current_jni_sources(self):
        expected_names = {
            "nativeInit", "nativeVersion", "nativeCreateDocument", "nativeDocumentInfo",
            "nativeDocumentName", "nativeCloseDocument", "nativeOpenDocuments", "nativeDebugPanic",
            "nativeAddLayer", "nativeRemoveLayer", "nativeRenameLayer", "nativeMoveLayer",
            "nativeSetActiveLayer", "nativeSetLayerVisible", "nativeSetLayerOpacity", "nativeSetLayerLocked",
            "nativeBrushSet", "nativeStrokeBegin", "nativeStrokePoints",
            "nativeStrokeEnd", "nativeStrokeCancel", "nativeUndo", "nativeRedo",
            "nativeRenderToBuffer", "nativeRenderEditorFrame", "nativeRenderThumbnail",
            "nativeBeginImageImport", "nativeGetImageImportQuadScreen",
            "nativeUpdateImageImportQuadFromScreen", "nativeCancelImageImport", "nativeViewportUpdate",
        }
        self.assertEqual(set(EXP["natives"]), expected_names)
        self.assertEqual(EXP["natives"]["nativeCreateDocument"], ("long", ["java.lang.String", "int", "int", "int"]))
        self.assertEqual(EXP["natives"]["nativeOpenDocuments"], ("long[]", []))
        self.assertEqual(EXP["natives"]["nativeAddLayer"], ("long", ["long", "java.lang.String"]))
        self.assertEqual(EXP["natives"]["nativeStrokePoints"], ("void", ["long", "float[]"]))
        self.assertEqual(
            EXP["natives"]["nativeRenderToBuffer"],
            ("void", ["long", "int", "int", "java.nio.ByteBuffer"]),
        )
        self.assertEqual(
            EXP["natives"]["nativeRenderEditorFrame"],
            ("void", ["long", "int", "int", "java.nio.ByteBuffer", "boolean", "boolean"]),
        )
        self.assertEqual(
            EXP["natives"]["nativeRenderThumbnail"],
            ("void", ["long", "int", "int", "java.nio.ByteBuffer"]),
        )
        self.assertEqual(
            EXP["natives"]["nativeBeginImageImport"],
            ("void", ["long", "int", "int", "java.nio.ByteBuffer"]),
        )
        self.assertEqual(EXP["natives"]["nativeGetImageImportQuadScreen"], ("float[]", ["long"]))
        self.assertEqual(
            EXP["natives"]["nativeUpdateImageImportQuadFromScreen"],
            ("void", ["long", "float[]"]),
        )
        self.assertEqual(EXP["natives"]["nativeCancelImageImport"], ("void", ["long"]))
        self.assertEqual(len(EXP["subclasses"]), 9)
        self.assertTrue(EXP["bridge"].endswith(".core.RustBridge"))


FIXTURES = Path(__file__).resolve().parent / "fixtures" / "r8_real"


def historical_expectations():
    """Expect the native methods in the immutable baseline artifact, even when a test mutates its copy."""
    lines = (FIXTURES / "seeds.txt").read_text(encoding="utf-8").splitlines()
    present = {
        name for name in EXP["natives"]
        if any(line.startswith(f"{B}:") and f" {name}(" in line for line in lines)
    }
    result = dict(EXP)
    result["natives"] = {name: sig for name, sig in EXP["natives"].items() if name in present}
    # This fixture is an immutable excerpt from an older release. Keep only the
    # exception subclasses that its own seeds.txt actually records; new current
    # subclasses are verified by the synthetic/current-source tests instead.
    result["subclasses"] = [
        cls for cls in EXP["subclasses"]
        if any(line.startswith(f"{cls}:") for line in lines)
    ]
    return result


def real(mapping=None, seeds=None, usage=None):
    """Check unmodified historical R8 excerpts against their own API subset, not today's full JNI surface."""
    d = Path(tempfile.mkdtemp())
    for name, fn in (("mapping.txt", mapping), ("seeds.txt", seeds), ("usage.txt", usage)):
        text = (FIXTURES / name).read_text(encoding="utf-8")
        (d / name).write_text(fn(text) if fn else text, encoding="utf-8")
    return r.check_dir(d, historical_expectations())


class RealArtifactTests(unittest.TestCase):
    """Excerpts of the real R8 9.3.16 output of CI run #7 (see fixtures/r8_real/README.md)."""

    def test_historical_expectations_match_only_subclasses_in_the_fixture(self):
        historical = historical_expectations()
        fixture_lines = (FIXTURES / "seeds.txt").read_text(encoding="utf-8").splitlines()
        expected = {
            cls for cls in EXP["subclasses"]
            if any(line.startswith(f"{cls}:") for line in fixture_lines)
        }
        self.assertEqual(set(historical["subclasses"]), expected)
        self.assertLess(len(historical["subclasses"]), len(EXP["subclasses"]))

    def assertError(self, errors, *needles):
        self.assertTrue(errors, "expected an error, check returned success")
        joined = "\n".join(errors)
        for n in needles:
            self.assertIn(n, joined)

    def test_real_excerpts_pass(self):
        self.assertEqual(real(), [])

    def test_real_bridge_block_lists_only_clinit(self):
        lines = (FIXTURES / "mapping.txt").read_text(encoding="utf-8").splitlines()
        _, members, problems = r.parse_mapping(lines, {B})
        self.assertEqual(problems, [])
        self.assertEqual([(m["kind"], m["name"], m["obf"]) for m in members[B]], [("method", "<clinit>", "<clinit>")])

    def test_real_mapping_has_hyphen_names_and_removed_class_markers(self):
        lines = (FIXTURES / "mapping.txt").read_text(encoding="utf-8").splitlines()
        class_map, _, problems = r.parse_mapping(lines, set())
        self.assertEqual(problems, [])
        self.assertTrue(any("-" in name for name in class_map), "no class name with a hyphen in the fixture")
        self.assertTrue(any(obf.startswith("R8$$REMOVED$$CLASS$$") for obf in class_map.values()))

    def test_real_seeds_print_constructors_in_the_short_name_style(self):
        seeds = (FIXTURES / "seeds.txt").read_text(encoding="utf-8").splitlines()
        cls = EXP["subclasses"][0]
        short = cls.rsplit(".", 1)[-1]
        self.assertIn(f"{cls}: {short}(java.lang.String)", seeds)

    def test_historical_real_seed_excerpt_keeps_its_original_signatures(self):
        # This fixture predates the current drawing-session JNI API. Keep it as an immutable
        # historical R8 sample and assert only the native declarations it actually contains.
        seeds = set((FIXTURES / "seeds.txt").read_text(encoding="utf-8").splitlines())
        historical_lines = {
            f"{B}: java.lang.String nativeVersion()",
            f"{B}: void nativeInit(java.lang.String)",
            f"{B}: long nativeCreateDocument(java.lang.String,int,int,int)",
            f"{B}: long[] nativeOpenDocuments()",
            f"{B}: long nativeAddLayer(long,java.lang.String)",
            f"{B}: boolean nativeSetPixel(long,long,int,int,int)",
        }
        self.assertTrue(historical_lines.issubset(seeds))

    def test_real_data_with_a_renamed_native_method(self):
        mutate = lambda t: t.replace(  # noqa: E731
            f"{REAL_MAPPING_BRIDGE_LINE}\n", f"{REAL_MAPPING_BRIDGE_LINE}\n    {sig('nativeInit')} -> a\n", 1)
        self.assertIn("-> a", mutate((FIXTURES / "mapping.txt").read_text(encoding="utf-8")))
        self.assertError(real(mapping=mutate), "nativeInit", "renamed to a")

    def test_real_data_with_the_bridge_removed_by_r8(self):
        mutate = lambda t: t.replace(REAL_MAPPING_BRIDGE_LINE, f"{B} -> R8$$REMOVED$$CLASS$$7:", 1)  # noqa: E731
        self.assertError(real(mapping=mutate), "RustBridge", "removed by R8")

    def test_real_data_with_a_native_method_missing_from_seeds(self):
        drop = lambda t: t.replace(f"{B}: {sig('nativeDocumentInfo')}\n", "")  # noqa: E731
        self.assertError(real(seeds=drop), "nativeDocumentInfo", "is not kept")

    def test_real_data_with_a_constructor_missing_from_seeds(self):
        cls = EXP["subclasses"][-1]
        drop = lambda t: t.replace(f"{cls}: {cls.rsplit('.', 1)[-1]}(java.lang.String)\n", "")  # noqa: E731
        self.assertError(real(seeds=drop), cls, "constructor")

    def test_real_data_with_the_bridge_listed_as_removed_entirely(self):
        self.assertError(real(usage=lambda t: t + f"{B}\n"), "removed entirely")

    def test_real_usage_removes_only_harmless_members(self):
        # in the real run R8 removed $stable / INSTANCE / LIBRARY / <clinit> members, never a native method or a whole class
        usage = (FIXTURES / "usage.txt").read_text(encoding="utf-8")
        for name in EXP["natives"]:
            self.assertNotIn(name + "(", usage)
        self.assertEqual(real(), [])


if __name__ == "__main__":
    unittest.main()
