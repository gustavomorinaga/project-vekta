"""gen-hle-nids against ps3recomp's tools/gen_hle_nids.py: on a made-up libs/ and, where there is one, on the real tree
(PARITY_PS3RECOMP, else third_party/ps3recomp and work/ps3recomp-patched), copied: the file must be the same bytes."""
import os
import shutil

from case_kzbuild import put
from parity import REPO, Case

TREES = [t for t in os.environ.get("PARITY_PS3RECOMP", "").split(":") if t] or \
    [os.path.join(REPO, t) for t in ("third_party/ps3recomp", "work/ps3recomp-patched")]
TREES = [t for t in TREES if os.path.isfile(os.path.join(t, "tools", "gen_hle_nids.py"))]
PY = ["{python}", "{box}/ps3recomp/tools/gen_hle_nids.py"]
ENV = {"PS3RECOMP_DIR": "{box}/ps3recomp"}
ONE = """/* caf\u00e9: a comment s32 cellNot(void) */
#include "x.h"
static s32 cellStatic(void) {
}
s32 cellOne(u32 a, const char* b)
{
    if (sys_inner(a)) { return 0; }
}
  s32 cellIndented(void) {
u64 *sysTwo(
    void (*cb)(int),
    int n) {
}
s32 cellDeclared(void);
s32 cellAfter(void) { }
int _sys_three (void){
struct x { s32 y; }; s32 sceSameLine(void) {
s32 cellOne(void) {
statics32 cellNope(void) {
s32 my_cellFour(void) {
CellThing sceNpFive(void) { }
s32\tsceTabbed ( void ) \t {
""".encode("latin-1")


def tools(box, tree):
    for t in ("gen_hle_nids.py", "nid_database.py"):
        os.makedirs(f"{box}/ps3recomp/tools", exist_ok=True)
        shutil.copy(os.path.join(tree, "tools", t), f"{box}/ps3recomp/tools/{t}")


def small(box):
    tools(box, TREES[0])
    lib = f"{box}/ps3recomp/libs"
    put(f"{lib}/system/cellOne.c", ONE)
    put(f"{lib}/system/cellCrlf.c", ONE.replace(b"\n", b"\r\n").replace(b"cellOne", b"cellCr"))
    put(f"{lib}/system/other.c", b"void cellHidden(void) {\n}\n")
    put(f"{lib}/system/deep/sys_deep.c", b"void sys_deep(void) {\n}\n")
    put(f"{lib}/filesystem/cellSaveData.c", b"s32 cellSaveDataListAutoLoad(void)\n{\n}")
    put(f"{lib}/filesystem/tests/cellTest.c", b"s32 cellInATest(void) {\n}")
    put(f"{lib}/misc/sceEmpty.c", b"")
    put(f"{lib}/elsewhere/cellElse.c", b"s32 cellElse(void) {\n}\n")
    put(f"{lib}/misc/sceEmpty.h", b"")


def real(tree):
    def setup(box):
        tools(box, tree)
        shutil.copytree(os.path.join(tree, "libs"), f"{box}/ps3recomp/libs")
    return setup


def case(name, args, setup=small, **kw):
    return Case(name, "gen-hle-nids", "", ["--out", "{box}/gen/new/nids.cpp", *args], setup, ENV, py=PY, **kw)


CASES = [
    case("--all", ["--all"]),
    case("names", ["cellOne", "sys_deep", "cellElse", "cellOne"]),
    case("--all and a name", ["other", "--all"]),
    case("names nobody has", ["cellOne", "one", "zzz", "cell"]),
    case("no name", [], compare=("rc", "out", "tree")),
    Case("the default place", "gen-hle-nids", "", ["--all"], small, ENV, py=PY),
] if TREES else []
for t in TREES:
    CASES += [case(f"{os.path.basename(t)}, --all", ["--all"], real(t), ignore=("ps3recomp/*",)),
              case(f"{os.path.basename(t)}, by name", ["cellGcmSys", "sys_fs", "cellFs"], real(t), ignore=("ps3recomp/*",))]
