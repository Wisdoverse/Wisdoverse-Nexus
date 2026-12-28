# 复核保留的历史记录

[English](../../en/guides/history-replay.md)

[基线清单](/verification/baseline-history.csv)涵盖截至 #157 的 24 个已合并 PR。
通过公开 Git 引用可复现 124 个不同提交，其中主线有 30 个，分支有 94 个。
加上本地归档中的 176 个提交，共计 300 个。

GitHub REST 接口提供了 21 个 PR 的 79 个分支提交。
通过 Git 找回了 #110、#111 和 #112 的分支头，三个分支分别有 13、5 和 2 个提交。
#111 的 5 个提交也在 #110 中。

包括 #110、#111 和 #112 在内，22 个 PR 的分支头与主线对应的压缩合并提交具有相同的 Git 树。
#50 和 #121 合并前，主线各新增了一个提交。
这两个 PR 的分支头与压缩合并提交的树不同，但各自的分支改动与压缩合并提交的稳定补丁 ID 相同。
以各压缩合并提交的父提交为起点重放合并，24 次结果均与对应的压缩合并提交的树一致。
这项检查只能确认最终文件内容。

[后续清单](/verification/retained-history.csv)截至 `7dac2f9578e6`。
66 个已合并 PR 保留了 143 个分支提交。
`dad72afeec06` 同时出现在主线和 #188 的分支历史中，只计一次。去重后新增 208 个提交。

清单给出了提交与证据的对应关系，无法证明测试执行了每次中间变更。
早期归档中仍有 13 个混合提交难以归因。清单不涵盖这些引用之外的历史。

## 检查何时出现

后续清单中的 143 条引用在 `7dac2f9578` 都能定位。
其中 133 条的路径或完整名称在对应的分支提交和合并提交中也能找到。
另有 10 条指向后来才找到的检查。末列给出本次范围内主线在现有路径首次匹配的版本。

| 原 PR | 行数 | 引用 | 首次匹配 |
| --- | ---: | --- | --- |
| #160 | 1 | `packages/client-core/tests/controller.ts` | #165 (`2f653c4111f2`) |
| #169 | 1 | `room_api_counts_each_completion_once` | #214 (`3c942c1a7cd0`) |
| #169 | 1 | `ops/observability/generate-room-availability-tests.py` | #193 (`31a2d27ac388`) |
| #171 | 1 | `test_release_checks_readiness_of_the_built_image` | #223 (`973ad4513777`) |
| #188, #189 | 3 | `test_database_steps_run_ignored_tests_serially` | #223 (`973ad4513777`) |
| #188 | 2 | `collaboration_round_trips_path_ids` | #214 (`3c942c1a7cd0`) |
| #213 | 1 | `cli_join_order_checks` | #221 (`6dc7736635a5`) |

对于路径，用 `git cat-file -e REV:PATH` 逐版检查。对于名称，在对应路径执行 `git grep -F -e NAME REV -- PATH`。
这只能证明路径或名称出现过。更早的版本可能已有不同名称或等价的检查。

## 复算提交数

在完整克隆中运行[复算命令](../../en/guides/history-replay.md#reproduce-the-counts)。
使用 Python 3 和支持 `git merge-tree --write-tree` 的 Git。
默认使用上游远程仓库 `origin`。命令会写入 Git 对象库和获取记录，工作目录保持不变。
如有 `1e20b2d` 的独立本地归档，请将环境变量 `ARCHIVE` 设为该仓库路径。
没有本地归档时，命令只输出前三项。

按完整提交 ID 排序，每行一个 ID，最后一行也以换行符结束。
各集合的 SHA-256 摘要如下。

| 范围 | 提交数 | SHA-256 |
| --- | ---: | --- |
| 截至 #157 的公开基线 | 124 | `5354f65a4a645c8513223293a00e4522f80c52c1029b82319314b62e941a2440` |
| #157 以后 | 208 | `62076cf68a5951f4b60376f6fbb085ecf18352541af27b02f7b961ed76afcbac` |
| 全部公开引用 | 332 | `e45e3ec9edf6e202cd466f545bdba400c36918e304d009ae490c2e596d39419e` |
| 含归档的基线 | 300 | `a6af4a244eae0e9a1a4f3701001a8ccc13bfa113e602e94b5d3236ccb1773250` |
| 含本地归档的全部记录 | 508 | `b3c2f285127c42349d153f5e4459afcf9f00b8e46a49fa1fd49c22b9f0ca12d5` |
