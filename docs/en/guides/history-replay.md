# Replay the retained history

[简体中文](../../zh-CN/guides/history-replay.md)

The [baseline inventory](/verification/baseline-history.csv) covers 24 merged PRs through #157.
Public Git refs reproduce 124 distinct commits, with 30 on `main` and 94 on topic branches.
The local archive adds 176 commits for a total of 300.

The GitHub REST API supplied 79 topic commits from 21 PRs.
Git supplied the heads of #110, #111, and #112, with 13, five, and two commits respectively.
All five commits from #111 also appear in #110.

For 22 PRs, including #110, #111, and #112, the topic head and the squash commit have identical trees.
For #50 and #121, `main` advanced by one commit before each merge.
The trees differ, but each topic change and its squash commit have the same stable patch ID.
Replaying each of the 24 merges on the squash commit's parent reproduces its tree.
This check establishes final file contents only.

The [later inventory](/verification/retained-history.csv) ends at `7dac2f9578e6`.
It covers 143 topic commits from 66 merged PRs.
Commit `dad72afeec06` appears on the main branch and in the history of #188.
Counting it once adds 208 distinct commits.

The review covers 332 publicly retrievable commits and 508 with the archive.
Thirteen mixed changes in the old archive still have uncertain attribution.
The inventory links commits to evidence. It does not show that a test exercised each intermediate change.

## When the checks appeared

All 143 references in the later inventory resolve at `7dac2f9578`.
For 133 rows, the path or exact name also appears at both the topic commit and the corresponding merge.
Ten rows refer to checks that we located at a later revision.
The last column gives the first mainline match at the current path in this range.

| Original PR | Rows | Reference | First match |
| --- | ---: | --- | --- |
| #160 | 1 | `packages/client-core/tests/controller.ts` | #165 (`2f653c4111f2`) |
| #169 | 1 | `room_api_counts_each_completion_once` | #214 (`3c942c1a7cd0`) |
| #169 | 1 | `ops/observability/generate-room-availability-tests.py` | #193 (`31a2d27ac388`) |
| #171 | 1 | `test_release_checks_readiness_of_the_built_image` | #223 (`973ad4513777`) |
| #188, #189 | 3 | `test_database_steps_run_ignored_tests_serially` | #223 (`973ad4513777`) |
| #188 | 2 | `collaboration_round_trips_path_ids` | #214 (`3c942c1a7cd0`) |
| #213 | 1 | `cli_join_order_checks` | #221 (`6dc7736635a5`) |

For a path, check each revision with `git cat-file -e REV:PATH`.
For a name, use `git grep -F -e NAME REV -- PATH` at the indicated path.
These checks establish presence only. A renamed or equivalent test might have existed earlier.

## Reproduce the counts

Use Python 3 and a full clone with Git that supports `git merge-tree --write-tree`.
If `origin` points elsewhere, substitute the name of the upstream remote.
If the archive is available, set `ARCHIVE` to its repository path with `export`.
Otherwise, leave `ARCHIVE` unset.
Run the commands from the repository root.
Git writes objects and fetch metadata. It leaves the working tree unchanged.

```sh
git fetch --no-tags origin $(awk -F, 'FNR > 1 {print "refs/pull/" $1 "/head"}' \
  docs/public/verification/baseline-history.csv docs/public/verification/retained-history.csv | sort -u)
python3 -E - <<'PY'
import csv, hashlib, os, subprocess
from collections import defaultdict

def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()

def revisions(spec):
    return set(git("rev-list", spec).splitlines())

def commit(oid):
    return git("rev-parse", "--verify", oid + "^{commit}")

def patch(a, b):
    diff = subprocess.check_output(["git", "diff", "--binary", a, b])
    return subprocess.check_output(["git", "patch-id", "--stable"], input=diff).split()[0]

def show(ids):
    data = ("\n".join(sorted(ids)) + "\n").encode()
    print(len(ids), hashlib.sha256(data).hexdigest())

main = revisions("5ffd1ca")
topics = {}
with open("docs/public/verification/baseline-history.csv") as f:
    for pr, base, head, landed, count, result in list(csv.reader(f))[1:]:
        assert landed in main and pr not in topics
        topics[pr] = revisions(base + ".." + head)
        assert len(topics[pr]) == int(count)
        tree = git("rev-parse", landed + "^{tree}")
        assert git("merge-tree", "--write-tree", landed + "^", head) == tree
        same = git("rev-parse", head + "^{tree}") == tree
        assert result == ("equal" if same else "main_advanced")
        assert same == (pr not in {"50", "121"})
        if not same:
            assert git("rev-parse", landed + "^^") == base
            assert patch(base, head) == patch(landed + "^", landed)
assert len(topics) == 24 and topics["111"] <= topics["110"]
initial = main | set.union(*topics.values())
assert len(main) == 30 and len(initial) == 124

groups = defaultdict(list)
with open("docs/public/verification/retained-history.csv") as f:
    for row in csv.DictReader(f):
        groups[commit(row["main_commit"])].append(commit(row["topic_commit"]))
later = revisions("5ffd1ca.." + row["main_commit"])
assert later == groups.keys()
unique = set()
for landed, history in groups.items():
    head = history[-1]
    assert git("rev-parse", head + "^{tree}") == git("rev-parse", landed + "^{tree}")
    assert revisions(landed + "^.." + head) == set(history) - later
    assert len(history) == len(set(history))
    for shared in set(history) & later:
        git("merge-base", "--is-ancestor", shared, head)
    unique.update(history)
assert later & unique == {commit("dad72afeec06")}
extra = later | unique
assert initial.isdisjoint(extra)
show(initial)
show(extra)
show(initial | extra)
if os.getenv("ARCHIVE"):
    archive = set(git("-C", os.environ["ARCHIVE"], "rev-list", "1e20b2d").splitlines())
    assert len(archive) == 176 and archive.isdisjoint(initial | extra)
    show(initial | archive)
    show(initial | extra | archive)
PY
```

The first three lines cover the public baseline, the later commits and the union of both sets.
With the archive, the last two lines cover the extended baseline and the full inventory.
Each line gives the count and SHA-256 digest of sorted full commit IDs, with a newline after each ID.

```text
124 5354f65a4a645c8513223293a00e4522f80c52c1029b82319314b62e941a2440
208 62076cf68a5951f4b60376f6fbb085ecf18352541af27b02f7b961ed76afcbac
332 e45e3ec9edf6e202cd466f545bdba400c36918e304d009ae490c2e596d39419e
300 a6af4a244eae0e9a1a4f3701001a8ccc13bfa113e602e94b5d3236ccb1773250
508 b3c2f285127c42349d153f5e4459afcf9f00b8e46a49fa1fd49c22b9f0ca12d5
```
