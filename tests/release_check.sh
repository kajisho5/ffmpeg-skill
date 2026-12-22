#!/usr/bin/env bash
# Pre-release smoke test. Run before `npm publish`; exits non-zero on any problem.
#   1. the packed tarball contains SKILL.md, scripts/, references/, mcp/, bin/
#   2. the tarball installs via the real installer into a temp HOME
#   3. every installed script answers --help
#   4. the MCP server lists tools
#   5. contract --json from the packed copy and the installed copy; every declared tool exists and answers --help
#   6. MCP tools/list == contract tools; doctor finds every required capability
#   7. test suites (tests/test_all.py, tests/test_contract.py) and the contract evals
#   8. (optional, --reference) pinned phone clip from the checkout,
#      (optional, --reference-vfr) pinned Android sample from the local cache, or
#      (optional, --corpus [ID,ID]) tests/corpus.py --strict on downloaded real files: the whole
#      manifest, or the samples named; one that is not cached fails, and is named
set -euo pipefail
# before the long part: a mistyped flag used to pass every step but the one it asked for
case "${1:-}" in
  "" | --reference | --reference-vfr | --corpus) ;;
  *) echo "FAIL: unknown option '$1' (--reference, --reference-vfr, --corpus [ID,ID])"; exit 2 ;;
esac
FOOTAGE="none checked (--reference, --reference-vfr or --corpus checks some)"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
TMP="$(mktemp -d -t ffskill-release-XXXXXX)"
trap 'rm -rf "$TMP"' EXIT

echo "== 1. pack contents"
npm pack --pack-destination "$TMP" >/dev/null 2>&1
TGZ="$(ls "$TMP"/*.tgz)"
LIST="$(tar -tzf "$TGZ")"
for need in package/SKILL.md package/scripts/_common/__init__.py package/scripts/_contract.py package/scripts/probe.py package/references/scripts.md package/references/devices.md package/mcp/server.py package/bin/install.js; do
  echo "$LIST" | grep -qx "$need" || { echo "FAIL: $need missing from the package"; exit 1; }
done
# docs/design-decisions.md: the maintainer diary stays in git and out of the tarball.
# scripts.md, devices.md, ci-platform-pitfalls.md and docs/contract.md are the ones that ship.
if echo "$LIST" | grep -qx "package/references/process-pitfalls.md"; then
  echo "FAIL: references/process-pitfalls.md must not be in the npm package"
  exit 1
fi
# bytecode a local run left under scripts/ (#467 A222): "files" wins over .npmignore, so only its
# negated entries keep it out, and a checkout that has run the tests is where it shows up
if echo "$LIST" | grep -Eq '(__pycache__/|\.py[co]$)'; then
  echo "FAIL: compiled Python bytecode in the npm package: $(echo "$LIST" | grep -E '(__pycache__/|\.py[co]$)' | head -3 | tr '\n' ' ')"
  exit 1
fi
echo "   ok ($(echo "$LIST" | wc -l | tr -d ' ') files)"

echo "== 2. install from the tarball into a temp HOME"
mkdir -p "$TMP/home" "$TMP/pkg"
tar -xzf "$TGZ" -C "$TMP/pkg"
HOME="$TMP/home" node "$TMP/pkg/package/bin/install.js" >/dev/null
for d in SKILL.md scripts references mcp package.json; do
  [ -e "$TMP/home/.claude/skills/ffmpeg-skill/$d" ] || { echo "FAIL: $d not installed"; exit 1; }
done
if [ -e "$TMP/home/.claude/skills/ffmpeg-skill/references/process-pitfalls.md" ]; then
  echo "FAIL: references/process-pitfalls.md was installed from the package"
  exit 1
fi
echo "   ok"

echo "== 3. every script answers --help"
# _common was the one file here with no --help; it is a package directory since the refactor
# after 1.15.0, which scripts/*.py does not match, so every file this glob finds answers --help.
for f in "$TMP"/home/.claude/skills/ffmpeg-skill/scripts/*.py; do
  python3 "$f" --help >/dev/null 2>&1 || { echo "FAIL: $(basename "$f") --help"; exit 1; }
done
echo "   ok"

echo "== 4. MCP server lists tools"
# Default tools/list is the core 12 (1.18.3). This step checks the full catalogue, which is
# what step 6 compares to the contract. FFMPEG_SKILL_MCP_FULL=1 is that catalogue; without it
# --list prints 12 and the >= 15 floor below fails, and step 6's names == contract fails too.
n="$(FFMPEG_SKILL_MCP_FULL=1 python3 "$TMP/home/.claude/skills/ffmpeg-skill/mcp/server.py" --list | wc -l | tr -d ' ')"
[ "$n" -ge 15 ] || { echo "FAIL: MCP server lists only $n tools"; exit 1; }
echo "   ok ($n tools)"

INST="$TMP/home/.claude/skills/ffmpeg-skill"
echo "== 5. contract from the packed and the installed copy"
node "$TMP/pkg/package/bin/install.js" contract --json --static > "$TMP/contract_pkg.json" || { echo "FAIL: contract --json (packed)"; exit 1; }
python3 "$INST/scripts/_contract.py" --json --static > "$TMP/contract_inst.json" || { echo "FAIL: contract --json (installed)"; exit 1; }
python3 - "$TMP/contract_pkg.json" "$TMP/contract_inst.json" "$INST" "$ROOT" <<'PY'
import json, subprocess, sys
pkg, inst, skill, root = json.load(open(sys.argv[1])), json.load(open(sys.argv[2])), sys.argv[3], sys.argv[4]
assert pkg["tools"] == inst["tools"], "packed and installed contracts differ"
assert pkg["skill"]["version"] == json.load(open(root + "/package.json"))["version"], "installed contract has the wrong version"
assert "contract_version" in pkg and pkg["contract_version"] != pkg["skill"]["version"]
for t in pkg["tools"]:
    path = skill + "/" + t["executable"]
    subprocess.run([sys.executable, path, "--help"], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
print(f"   ok ({len(pkg['tools'])} tools, contract {pkg['contract_version']}, skill {pkg['skill']['version']})")
PY

echo "== 6. MCP tools == contract tools; doctor"
python3 - "$TMP/contract_inst.json" "$INST" <<'PY'
import json, os, subprocess, sys
doc = json.load(open(sys.argv[1]))
env = dict(os.environ, FFMPEG_SKILL_MCP_FULL="1")
listed = subprocess.run([sys.executable, sys.argv[2] + "/mcp/server.py", "--list"], stdout=subprocess.PIPE, text=True, check=True, env=env).stdout
names = {l.split()[0] for l in listed.splitlines() if l.strip()}
want = {t["name"] for t in doc["tools"]}
assert names == want, f"MCP {sorted(names ^ want)} differs from contract"
# tools/list inputSchema must be the translation of the installed contract's ToolSpecs
sys.path.insert(0, sys.argv[2] + "/scripts")
import _contract
req = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}) + "\n"
resp = json.loads(subprocess.run([sys.executable, sys.argv[2] + "/mcp/server.py"], input=req, stdout=subprocess.PIPE, text=True, check=True, env=env).stdout.splitlines()[0])
mcp_tools = resp["result"]["tools"]
assert [t["name"] for t in mcp_tools] == [t["name"] for t in doc["tools"]], "MCP order differs from contract"
for entry, spec in zip(mcp_tools, doc["tools"]):
    assert json.dumps(entry["inputSchema"], sort_keys=True) == json.dumps(_contract.mcp_input_schema(spec), sort_keys=True), f"{entry['name']}: inputSchema not derived from the contract"
print(f"   ok ({len(names)} tools, inputSchema derived from the contract)")
PY
python3 "$INST/scripts/_contract.py" doctor >/dev/null || { echo "FAIL: doctor reports missing required capabilities"; python3 "$INST/scripts/_contract.py" doctor; exit 1; }
echo "   doctor ok"

echo "== 7. tests and contract evals"
python3 tests/test_all.py >"$TMP/test_all.log" 2>&1 || { tail -30 "$TMP/test_all.log"; echo "FAIL: tests/test_all.py"; exit 1; }
python3 tests/test_contract.py >"$TMP/test_contract.log" 2>&1 || { tail -30 "$TMP/test_contract.log"; echo "FAIL: tests/test_contract.py"; exit 1; }
python3 evals/contract/check.py >/dev/null || { echo "FAIL: evals/contract/check.py"; exit 1; }
echo "   ok"

if [ "${1:-}" = "--reference" ]; then
  echo "== 8. pinned phone reference (offline)"
  python3 tests/corpus.py --reference --expect --verify --quick
  FOOTAGE="phone_sea"
elif [ "${1:-}" = "--reference-vfr" ]; then
  echo "== 8. pinned Android reference (offline)"
  python3 tests/corpus.py --reference-vfr --expect --verify --quick
  FOOTAGE="android_screen"
elif [ "${1:-}" = "--corpus" ]; then
  echo "== 8. real-device corpus (quick)"
  python3 tests/corpus.py --strict --expect --verify --quick ${2:+--only "$2"}
  FOOTAGE="${2:-every sample of tests/corpus.py}"
fi
echo "release check passed: $(node -p "require('./package.json').version"); real footage: $FOOTAGE"
