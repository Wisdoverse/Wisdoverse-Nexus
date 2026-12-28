# Source size and the 50% target

[简体中文](../../zh-CN/performance/source-size.md)

The [roadmap count](../roadmap.md#results-and-remaining-gates) grew by 3,336 lines from `5ffd1ca` through `7dac2f9578`.
The target of 26,763 lines requires a further net reduction of 30,099 lines.
Test and benchmark paths grew by 3,475 lines. All remaining paths together shrank by 139 lines.

| Revision | Files | Lines | Test and benchmark paths | Other paths |
| --- | ---: | ---: | ---: | ---: |
| `5ffd1cae8f` | 410 | 53,526 | 9,026 | 44,500 |
| `973ad45137` | 421 | 56,353 | 11,976 | 44,377 |
| `fa174150f9` | 421 | 56,446 | 12,069 | 44,377 |
| `35679d15f5` | 421 | 56,446 | 12,069 | 44,377 |
| `a56685c84f` | 422 | 56,196 | 11,819 | 44,377 |
| `31d9033616` | 423 | 56,273 | 11,897 | 44,376 |
| `232c93aa0a` | 425 | 56,487 | 12,107 | 44,380 |
| `aea0859711` | 425 | 56,323 | 12,107 | 44,216 |
| `feb92f6b1c` | 425 | 56,347 | 12,107 | 44,240 |
| `007fdebfd0` | 425 | 56,428 | 12,188 | 44,240 |
| `390f479c13` | 426 | 56,373 | 12,188 | 44,185 |
| `a70eab6e8a` | 426 | 56,517 | 12,236 | 44,281 |
| `41535574e0` | 426 | 56,524 | 12,245 | 44,279 |
| `bb16455fa2` | 431 | 56,799 | 12,439 | 44,360 |
| `55514915b8` | 432 | 56,837 | 12,476 | 44,361 |
| `7dac2f9578` | 432 | 56,862 | 12,501 | 44,361 |

[Counts for 13, 15 and 16 extensions](/verification/source-counts.csv)

The test column counts paths with a `test`, `tests`, `__tests__`, `benches`, `e2e` or `smoke` component.
It also counts `tests.rs` and filenames with `.test.` or `.spec.`.
Each line contributes once. Other paths can contain inline tests. The total includes comments and blank lines.

In the original baseline, Rust files outside test and benchmark paths alone contained 36,435 lines.
At the latest snapshot they contain 36,627 lines.
Even if every other line disappeared, reaching the target would require removing at least 9,864 lines from these Rust paths.

## What shrank

- The changed gateway benchmarks and their helper shrank from 345 to 154 Rust lines at `a56685c`.
  The directory includes 85 unchanged lines for room membership, so its total fell from 430 to 239.
  Some WebSocket code moved to shared test support.
  The nine affected Rust files together shrank from 1,070 to 820 lines, or 23.4%.
- The collaboration directory at `aea0859711` shrank from 972 to 808 Rust lines, including tests.
  The interface still owns the public request and response types.
- The nine affected Web list files at `390f479c13` shrank from 398 to 343 lines, including the shared styles.
  The subsequent narrow layout fix added styles and a browser test.

## Limit of literal duplicate removal

Count every repeated sequence of five adjacent lines within or across files.
Strip leading and trailing whitespace from each line. Include overlapping sequences and blank lines.
Count each covered position only once, including the first copy.

| Revision | Total | Covered positions | Remaining lines |
| --- | ---: | ---: | ---: |
| `5ffd1cae8f` | 53,526 | 9,919 | 43,607 |
| `973ad45137` | 56,353 | 6,234 | 50,119 |
| `7dac2f9578` | 56,862 | 5,884 | 50,978 |

Any deletion confined to this set removes at most the number of covered positions.
Even deleting every copy leaves more than 26,763 lines.
Such deletion can break the build. The bound applies to one pass with this matching rule.
It says nothing about semantic refactoring or a change to the supported features.

For example, a downstream Rust crate can implement its own trait separately for `nexis_ai::mcp::ProviderKind` and `nexis_mcp::ProviderKind`.
Aliasing the types makes those implementations conflict with error `E0119`.

Run the counter with Python 3.9 or later from the repository root.
It prints the total, the covered positions and the remainder.

```sh
revision=7dac2f9578e6
python3 - "$revision" <<'PY'
import subprocess
import sys
from collections import defaultdict

width = 5
extensions = "rs ts tsx js jsx mjs py sh sql proto css html vue".split()
paths = ["*." + ext for ext in extensions]
files = subprocess.check_output(["git", "grep", "-Ilz", "-e", "^", sys.argv[1], "--", *paths])
windows = defaultdict(list)
total = 0
for name in files.split(b"\0")[:-1]:
    blob = subprocess.check_output(["git", "show", name])
    lines = [line.strip() for line in blob.removesuffix(b"\n").split(b"\n")]
    total += len(lines)
    for i in range(len(lines) - width + 1):
        windows[tuple(lines[i:i + width])].append((name, i))
hits = {(name, i + j) for starts in windows.values() if len(starts) > 1
        for name, i in starts for j in range(width)}
print(total, len(hits), total - len(hits))
PY
```
