# QP-1 的 HTTP 请求取消实验

[English](../../en/performance/cancelled-clients.md) · [房间负载](qp1-room-load.md) · [网关配对实测](gateway-validation.md)

[RD-012 的 12 次完整运行](/benchmarks/qp1-slot-pairs.csv)均未通过 QP-1 的两项验收门槛，分别是延迟（QG-02）和按实际请求次数计算的 HTTP 成功率（QG-03）。
各次运行使用同一份 `d6d4b1c` 网关二进制文件。
请求取消后，负载生成器 A（`d6d4b1c`）继续使用原客户端。
任务取消或负载生成器在截止时间中断请求时，B（`2898d57`）会更换客户端。
两者都不重试。

## 按计划时间计算的结果

两组各运行六次，每组计划发起 756,000 次 HTTP 请求，投递 5,400,000 条 WebSocket 消息。
每对用 B 的按时完成率减去 A 的按时完成率，再取六个差值的中位数。

| 从计划时间起两秒内完成的操作 | A | B | 差值中位数（百分点） | B 按时完成率较低的组别 |
| --- | --- | --- | --- | --- |
| HTTP 响应验证 | 586,125 | 606,335 | +3.2893 | 第 2、3 对 |
| WebSocket 投递 | 4,291,960 | 4,659,892 | +7.9791 | 第 2 对 |

A 有 79 次请求在达到并发上限时被跳过。B 有 7,954 次因并发受限而跳过，另有 716 次在发起前就已过期。
A 和 B 中分别有 1,060 次和 183,358 次投递迟到。
测量期内，每条已获写入确认的消息最终都到达了房间的十个订阅端。

完整房间历史按时通过验证的次数从 70,784 降至 38,525。
各次运行的 HTTP 延迟第 95 百分位数取中位数后，A 为 802 毫秒，B 为 1,550 毫秒。
WebSocket 投递的同一指标从 270 毫秒升至 1,711 毫秒。
共享主机的负载有波动，无法单凭这些运行确定差异的原因。

即使 B 全部按时完成，HTTP 验证次数最多也只有 A 的约 1.290 倍，WebSocket 投递次数最多约为 1.258 倍。
这些计数无法证明端到端速度达到原来的 100 倍。

## 排空后的回读和探测

每次完整运行的八项 `readback.checks` 均通过。
测量期内，A 有 110,666 次写入未收到 HTTP 确认。其中 32 次出现在内存中的房间历史里，订阅者共收到对应消息 320 次。
B 有 61,114 次写入未收到确认，其中 11,879 次出现在历史里，订阅者共收到对应消息 118,790 次。
回读无法证明消息已持久化。

两组各用现有客户端探测 `/ready` 960 次。A 有 511 次触发 `PoolTimeout`，B 为零次。
其余探测和 12 个新客户端的探测均收到 HTTP 200。
探测结果无法解释此前的超时。

## 为什么拿到客户端仍可能发不出请求

首次读取中断后，负载生成器 A 后续的 24 次读取没有一次按时成功。
B 的 24 次读取全部按时成功。没有中断时，两组各有 18 次读取，全部按时成功。

调度器最多接纳 160 个任务。每个任务最多占用 160 个客户端中的一个。
调度开始前，准备工作已经结束。事件循环不会在从列表取出或放回客户端时切换任务。
如果每个借用客户端的任务都在结束前归还一个客户端，已接纳的任务取客户端时，其他任务最多占用 159 个。
因此列表里一定还有客户端。该客户端能否使用它唯一的连接，仍需验证。
负载生成器优先使用最近归还的客户端，连续请求可能反复遇到同一问题。

### 两个版本分别归还哪个客户端

| 负载生成器 | 提交 | `tests/smoke/qp1_room_load.py` 的 SHA-256 |
| --- | --- | --- |
| A | `d6d4b1c978762d961d29b465b7ce1b26fed56938` | `dc9aea3f556361c62faef2db515756ba1ae4e0ae1a252a9f1041c34942daf0d4` |
| B | `2898d5769811401fc20032b18fa7cb8f4b798466` | `297a599ae2ffd3656f7b03919a6bf76f14c067131d6414b4302d7c760cb2eec2` |

A 总是归还原客户端。如果负载生成器在截止时间中断请求，或任务收到 `asyncio.CancelledError`，B 会关闭原客户端并补回一个新客户端。
前一种情况，B 记录 `timeout`。后一种情况，B 继续向上抛出取消异常。两组都不重试请求。
如果 HTTPX 在负载生成器的截止时间之前抛出 `httpx.TimeoutException`，两组都记录 `timeout` 并归还原客户端。

### 连续三次读取房间历史

对照实验使用 Python 3.13.5、HTTPX 0.28.1 和 httpcore 1.0.9，连接回环服务器，只有一个客户端槽位。
服务器返回状态码 200 和 `[]`。客户端最多使用一条连接，HTTPX 超时时间为 0.5 秒。
注入中断时，跟踪钩子只把第一次读取的 `asyncio.timeout_at` 截止时间提前到当前时刻。
奇数轮先跑 A，偶数轮先跑 B。下表每行对应一组三次读取，六轮结果完全相同。
每轮有两个中断点，每个中断点后各读两次，因此每组共有 24 次后续读取。

| 第一次读取 | A 第 1、2、3 次 | B 第 1、2、3 次 | 服务器收到的 A 组请求数 | 服务器收到的 B 组请求数 |
| --- | --- | --- | --- | --- |
| 无中断 | 成功、成功、成功 | 成功、成功、成功 | 3 | 3 |
| `http11.response_closed.started` | 超时、超时、超时 | 超时、成功、成功 | 1 | 3 |
| `connection.connect_tcp.complete` | 超时、超时、超时 | 超时、成功、成功 | 0 | 2 |

每次注入中断时，只有第一次读取触发了负载生成器的截止时间。两组结束时都保留了一个槽位。
A 的后两次读取都没有到达服务器。B 的后两次读取均到达服务器，并在各自启动后两秒内通过校验。
另外的完整负载实验使用同一份由 `d6d4b1c` 构建的发布版网关二进制文件，其 SHA-256 为 `e61e5b853190e7f6d0ff767da708cc8c50a1c15a113050a1b49fea7156626e8e`。
对照实验无法确定完整负载实验中有多少次超时源于这一机制。

### 客户端归属检查覆盖哪些情况

检查使用两个模拟客户端运行 `Workload.request`。一个请求持续持有其中一个客户端，另一个槽位依次执行三步。
每步有六种情况，分别是成功、截止时间中断、任务取消、`httpx.ReadTimeout`、`httpx.ReadError` 和尝试前过期。
尝试前过期时不发送请求。每步结束后，检查程序核对可用客户端的身份、关闭记录和已创建的客户端总数。
持续占用客户端的请求结束后，列表中必须有两个不同的客户端。

216 个序列中，152 个包含中断。A 在这 152 个序列中都违反了替换规则，全部 648 个检查点中有 344 个不符合预期。
一次偏差可能持续多步。所有序列中共发生 216 次中断。
B 通过了全部 648 个检查点。该结论假设关闭和创建客户端均成功。
枚举只覆盖一种请求重叠方式和连续三步，无法证明连接可用，也没有覆盖所有任务交错顺序。

## 如何解读配对运行结果

本研究比较两个运行器，按 `AB BA AB BA AB BA` 的顺序运行六对。A 是本次对比的基线。
配对结果排除短时检查和预试验，保留未达到[验收配置 QP-1 门槛](../guides/roadmap-execution.md#验收配置-qp-1)的运行。
每次运行都在 Linux 本机回环网络上启动新客户端和一个新的内存网关。各轮共用从 `d6d4b1c` 按默认特性构建的同一份发布版二进制文件。
运行器使用 Python 3.13.5、HTTPX 0.28.1、httpcore 1.0.9、AnyIO 4.16.0 和 websockets 17.1。各轮都使用第 3 版报告。

十个房间起初都为空，每个房间有十个已认证的 WebSocket（WS）订阅者，包括发送者。
运行器每秒计划发起 50 次已认证的 HTTP 写入，每次写入 1 KiB，另有十次房间列表读取和十次完整历史读取。
预热 300 秒后保留已有消息。接下来的 1,800 秒测量期内，计划发起 126,000 次 HTTP 请求并投递 900,000 次。
运行器最多允许 160 个并发请求，每个请求独占一个单连接客户端。运行器从不重试。
已过期或因达到并发上限而跳过的请求只计入计划总数。每次未发出的写入仍对应十次计划投递。

按计划计算时，HTTP 响应须在计划请求时间起两秒内通过验证，WS 消息须在计划写入时间起两秒内到达。
所有 HTTP 任务结束后，运行器等到计划测量结束时间之后的第 4 秒。
如果已经过了这个时间点，运行器直接继续。后续回读和探测不计入负载结果或延迟样本。

每对运行中，用 B 的按时完成率减去 A 的按时完成率，再乘以 100，得到百分点（pp）差值。
按计划时间计算时，分母为计划数。按实际发起时间计算时，分母为实际发起的 HTTP 请求数。
报告列出六个差值的中位数和范围。
对于计划任务，若 A 按时完成数大于零，B 与 A 的按时完成数之比最多为 `计划数 / A 按时完成数`。
这种固定负载无法测出最大容量，也无法证明端到端速度达到原来的 100 倍。

每次运行分别评估两项验收门槛（QG）。QG-03 要求至少 99.9% 的 HTTP 尝试在实际开始后两秒内通过验证。
HTTP 延迟只统计这些成功请求，从实际开始计至验证完成，包括 JSON 解码。
WS 延迟从实际开始尝试写入、尚未准备载荷时算起，到订阅者读到首个匹配帧、尚未解码时为止。
WS 样本包括迟到的投递和未收到 HTTP 确认的投递。缺失的投递没有延迟样本。
QG-02 要求 HTTP 延迟的第 95 和第 99 百分位数（p95 和 p99）分别不超过 200 和 500 毫秒。该门槛还要求 WS 延迟的 p95 不超过 500 毫秒。

两个 Linux 控制组各有 4 GiB 内存上限，均禁用交换空间。网关组的 CPU 配额相当于两个核心。
运行器在网关组启动。驱动程序识别出网关后，将运行器移入观察程序所在的客户端控制组。
客户端组自身不设 CPU 配额。网关组可能仍承担早期资源开销。
控制组汇总值涵盖启动、预热、测量、排空和后续检查，直到进程退出。

运行器在测量期内每秒采集一次网关常驻内存（RSS）和 CPU 时间。采样可能遗漏短时峰值。
两个组都没有预留核心。共享主机负载可能影响双方，因此这些运行无法证明满足专用资源下的 QP-1 验收要求或 24 小时稳定性要求。

### 四项计数的含义

预热结束时没有网关计数器快照。每条路由的 `both_` 列合并预热和测量两个阶段。

| 计数 | 观测时点 |
| --- | --- |
| T，尝试数 | 压测程序在计划截止时间前开始请求。跳过的请求不计入。 |
| C，处理成功数 | 处理函数在序列化响应前记录成功。首次读取 `/metrics` 时取得该值。 |
| K，已知状态码数 | HTTPX 返回已缓冲的完整响应后，压测程序取得 HTTP 状态码。 |
| S，按时成功数 | 压测程序从实际开始请求起两秒内完成校验。按计划时间统计时另算截止时间。 |

每次启动全新的网关。排除其他流量和重试。
确认处理函数的错误数为零，已知状态码均符合预期，且尝试失败的原因只有超时。
在这些条件下，核对 `0 ≤ S ≤ K ≤ C ≤ T`。
超时总数为 `(T − C) + (C − K) + (K − S)`。
三项依次表示没有处理成功记录的尝试、处理成功但客户端未取得状态码的请求、取得状态码但超时的请求。
这些汇总数据无法判断哪些请求曾排队，也无法确定超时原因。

等待期结束且订阅关闭后，独立客户端读取 `/metrics`，校验十个房间的完整历史，再次读取 `/metrics`。
只有 `list_messages` 的成功数应增加十次。回读不完整时，不能使用上述拆分。
对写入请求，确认每个已记录的 201 都有有效确认，包括迟到的确认。
按序号和消息 ID 核对写入确认、历史与 WebSocket 到达记录。
未收到确认的写入中，历史中可见的有 `C − K` 条，不可见的有 `T − C` 条。
每条可见写入可观测到零至十次投递。历史和投递记录都不能证明持久性。

回读后，探针并发使用每个槽位及一个新客户端各请求一次 `/ready`，并单列最后归还的槽位。
每次探测等待连接的上限为 2 秒，HTTPX 其他阶段各限 30 秒，外层总超时为 31 秒。
`PoolTimeout` 只能说明本次探测等待连接超时，无法解释此前的超时。


### 回读能确认什么

[早期诊断](gateway-validation.md)只返回 `TimeoutError`，没有指出失败的步骤。
当时进程以零状态退出，八项检查仍无法核实。
这次错误无法定位具体连接，也无法说明多少写入到达了存储层。

归档中的驱动用一个全新的客户端回读，每个请求限时 30 秒。
失败时保留已完成的观测，记录失败步骤。若检查不完整，驱动以非零状态退出。
房间历史未经校验时，不能把房间算作空房间。

首次运行 2B 时，外层会话以状态码 143 退出。最后一个样本位于第 1,458.152 秒，未取得负载报告。
[归档](/benchmarks/qp1-slot-pairs.json.gz)在 `interrupted` 中保留了这次运行的 24 个样本。
我们在 2A 开始前重跑了 2B。表中使用重跑结果。
主机负载和存储压力都有变化。中断原因仍无法确定。

部分运行中，网关进程的内存峰值读数（`VmHWM`）曾经下降。
1A 的末次采样为 254,096 KiB，之前的采样曾达到 254,816 KiB。
[Linux 手册](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)说明 `VmHWM` 和 `VmRSS` 都是近似值。
下表采用各控制组的内存峰值。一个控制组可以包含多个进程。

## 同一网关上的完整运行

下载[各轮计数](/benchmarks/qp1-slot-pairs.csv)或[原始报告和驱动](/benchmarks/qp1-slot-pairs.json.gz)。
归档含 500 行 Python，[房间分页初测](/benchmarks/room-page-pilot.json.gz)另含 175 行。
[源码统计](source-size.md)不含这些压缩记录。

每轮结束后，160 个客户端各接受一次探测。表格不含另用全新客户端做的那次探测。

### 各轮结果

| 轮次 | HTTP 发起数 | HTTP 按实际发起时间及时成功 | HTTP 按计划时间及时成功 | WS 按计划时间及时送达 | 探测返回 HTTP 200 | 探测返回 PoolTimeout |
| --- | --- | --- | --- | --- | --- | --- |
| 1A | 125,921 | 74,433 | 73,940 | 557,620 | 30 | 130 |
| 1B | 121,890 | 81,919 | 79,154 | 638,091 | 160 | 0 |
| 2B | 125,635 | 106,517 | 104,911 | 823,994 | 160 | 0 |
| 2A | 126,000 | 120,038 | 119,696 | 865,400 | 125 | 35 |
| 3A | 126,000 | 123,483 | 123,221 | 886,980 | 142 | 18 |
| 3B | 126,000 | 119,322 | 117,823 | 898,992 | 160 | 0 |
| 4B | 122,817 | 106,178 | 105,631 | 763,752 | 160 | 0 |
| 4A | 126,000 | 80,254 | 79,784 | 590,520 | 29 | 131 |
| 5A | 126,000 | 92,250 | 91,793 | 673,750 | 63 | 97 |
| 5B | 125,323 | 99,320 | 98,050 | 753,704 | 160 | 0 |
| 6B | 125,665 | 101,806 | 100,766 | 781,359 | 160 | 0 |
| 6A | 126,000 | 98,172 | 97,691 | 717,690 | 60 | 100 |

### 配对变化（B 减 A）

| 配对 | HTTP 按计划及时成功率（百分点） | HTTP 按实际发起时间及时成功率（百分点） | WS 按计划及时送达率（百分点） |
| --- | --- | --- | --- |
| 1 | 4.1381 | 8.0964 | 8.9412 |
| 2 | -11.7341 | -10.4854 | -4.6007 |
| 3 | -4.2841 | -3.3024 | 1.3347 |
| 4 | 20.5135 | 22.7586 | 19.2480 |
| 5 | 4.9659 | 6.0369 | 8.8838 |
| 6 | 2.4405 | 3.0995 | 7.0743 |
| 最小值 | -11.7341 | -10.4854 | -4.6007 |
| 中位数 | 3.2893 | 4.5682 | 7.9791 |
| 最大值 | 20.5135 | 22.7586 | 19.2480 |

### 测量阶段各路由合计

| 路由 | 组别 | 发起数 | 按实际发起时间及时成功 | 按计划时间及时成功 | 超时 | 无状态码 | 超时且有状态码 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 写入 | A | 539,936 | 429,260 | 429,205 | 110,676 | 110,666 | 10 |
| 写入 | B | 533,560 | 468,251 | 464,046 | 65,309 | 61,114 | 4,195 |
| 历史 | A | 107,993 | 73,231 | 70,784 | 34,762 | 30,842 | 3,920 |
| 历史 | B | 106,873 | 42,384 | 38,525 | 64,489 | 57,334 | 7,155 |
| 房间列表 | A | 107,992 | 86,139 | 86,136 | 21,853 | 21,853 | 0 |
| 房间列表 | B | 106,897 | 104,427 | 103,764 | 2,470 | 2,159 | 311 |

### 预热和测量阶段各路由合计

| 路由 | 组别 | T | C | K | S | T − C | C − K | K − S |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 写入 | A | 629,862 | 518,862 | 518,800 | 518,747 | 111,000 | 62 | 53 |
| 写入 | B | 623,557 | 574,320 | 562,413 | 558,172 | 49,237 | 11,907 | 4,241 |
| 历史 | A | 125,993 | 105,082 | 94,779 | 90,800 | 20,911 | 10,303 | 3,979 |
| 历史 | B | 124,870 | 123,910 | 67,394 | 60,209 | 960 | 56,516 | 7,185 |
| 房间列表 | A | 125,991 | 104,091 | 104,091 | 104,083 | 21,900 | 0 | 8 |
| 房间列表 | B | 124,894 | 123,867 | 122,734 | 122,415 | 1,027 | 1,133 | 319 |

### 资源使用和延迟

| 指标 | A（最小值 ／ 中位数 ／ 最大值） | B（最小值 ／ 中位数 ／ 最大值） |
| --- | --- | --- |
| HTTP p95（ms） | 174.610 / 802.234 / 1129.185 | 368.248 / 1550.161 / 1720.564 |
| HTTP p99（ms） | 1307.578 / 1862.574 / 1885.367 | 1778.804 / 1939.054 / 1957.946 |
| WS 送达 p95（ms） | 119.880 / 270.432 / 555.264 | 240.533 / 1710.908 / 2134.861 |
| WS 送达 p99（ms） | 193.653 / 519.519 / 1063.230 | 615.295 / 2269.086 / 2804.353 |
| 网关平均 CPU（核） | 0.207 / 0.244 / 0.350 | 0.310 / 0.339 / 0.360 |
| 客户端 cgroup CPU（s） | 896.914 / 1081.759 / 1435.814 | 880.365 / 1030.527 / 1397.514 |
| 客户端 cgroup 内存峰值（MiB） | 755.598 / 1131.004 / 1839.566 | 631.980 / 991.910 / 1921.344 |
| 网关 cgroup 内存峰值（MiB） | 248.855 / 328.029 / 418.512 | 464.145 / 805.145 / 976.137 |
| 客户端 cgroup CPU 压力 some（s） | 36.753 / 579.567 / 762.343 | 109.255 / 585.442 / 817.505 |
| 初始共用 cgroup 时长（s） | 0.701 / 0.829 / 1.340 | 0.329 / 0.903 / 1.149 |
| 网关 cgroup CPU 限流时长（s） | 0.000 / 0.000 / 0.000 | 0.000 / 0.000 / 0.000 |
| 开始时系统负载（1 分钟均值） | 16.618 / 60.228 / 104.631 | 7.265 / 60.566 / 91.614 |

## 不启动网关核对总数

在仓库根目录运行以下命令。第一行是 HTTP，第二行是 WS。
每行依次给出 A 和 B 的按时完成总数、配对变化中位数（百分点）以及相对 A 总数的最大可能倍数。

```bash
python3 -I - docs/public/benchmarks/qp1-slot-pairs.json.gz <<'PY'
import gzip, json, statistics, sys
with gzip.open(sys.argv[1]) as source:
    trials = json.load(source)["measurements"]
def counts(pair, side):
    report = trials[f"trial-{pair}{side}"]["report"]
    http, ws = report["http"]["total"], report["websocket"]
    assert (http["planned"], ws["planned_deliveries"]) == (126000, 900000)
    return http["good_within_2s_of_schedule"], ws["totals"]["received_by_schedule_deadline"]
assert len(trials) == 12
for i, planned in enumerate([126000, 900000]):
    a, b = ([counts(p, side)[i] for p in range(1, 7)] for side in "AB")
    changes = [100 * (y - x) / planned for x, y in zip(a, b)]
    print(sum(a), sum(b), round(statistics.median(changes), 4), round(6 * planned / sum(a), 5))
PY
```

```text
586125 606335 3.2893 1.28983
4291960 4659892 7.9791 1.25817
```

## 复现客户端测试和完整负载实验

我们使用 Rust 1.99.0 构建，目标为 `x86_64-unknown-linux-gnu`。二进制文件记录了 GCC 14.2.0 和 LLD 23.1.1。
在同一主机从干净的工作树重建时，摘要与原文件一致。其他主机尚未验证。

在 Linux 完整仓库的根目录启动新的 Bash 会话。
使用 Python 3.13.5、支持 `--python` 参数的 pip 和通过 rustup 安装的 Rust 1.99.0。
选择允许执行程序的临时目录。
使用已获授权管理 cgroup v2 CPU 和内存控制器的 systemd 用户会话。
执行前先审阅[归档输入](/benchmarks/qp1-slot-pairs.json.gz)。
SHA-256 摘要可以核对文件内容，无法验证归档来源。

```bash
set -euo pipefail
set -C
unset PYTHONOPTIMIZE PYTHONPATH
test "$(python3.13 --version)" = "Python 3.13.5"
test -r /sys/fs/cgroup/cgroup.controllers
systemd-run --user --scope --quiet -p Delegate=yes true
LAB=$(mktemp -d)
export LAB
echo "$LAB"
pool=$LAB/log/pool
mkdir -p "$LAB/controls" "$pool" "$LAB/log/driver"
A=d6d4b1c978762d961d29b465b7ce1b26fed56938
B=2898d5769811401fc20032b18fa7cb8f4b798466
python3.13 -I - "$LAB" "$A" "$B" <<'PY'
import gzip, hashlib, json, pathlib, sys
lab = pathlib.Path(sys.argv[1])
with gzip.open("docs/public/benchmarks/qp1-slot-pairs.json.gz") as archive:
    data = json.load(archive)
for name in ("pool-study.md", "cancellation.py", "ownership.py", "diagnostic.py", "probe.py", "run_trial.py"):
    item = data["inputs"][name]
    body = item["text"].encode()
    digest = hashlib.sha256(body).hexdigest()
    if digest != item["sha256"]:
        raise SystemExit(name)
    (lab / "controls" / name).write_bytes(body)
    (lab / "log/pool" / (name.split(".")[0] + ".sha256")).write_text(f"{digest}  {name}\n")
with (lab / "runners.sha256").open("x") as out:
    for side, tree, rev in zip("AB", ("baseline", "fixed"), sys.argv[2:]):
        entry = data["runner"][side]
        if entry["revision"] != rev:
            raise SystemExit(side)
        print(entry["sha256"], tree + "/tests/smoke/qp1_room_load.py", sep="  ", file=out)
PY
less "$LAB"/controls/*
```

审阅后在同一会话中继续。
每侧执行一次槽位归属检查。按交替顺序执行六对取消检查。
依赖文件固定了 HTTPX 0.28.1 和 websockets 17.1。

```bash
git fetch origin refs/pull/243/head
git merge-base --is-ancestor "$B" FETCH_HEAD
git worktree add --detach "$LAB/baseline" "$A"
git worktree add --detach "$LAB/fixed" "$B"
cd "$LAB"
sha256sum -c runners.sha256
(cd controls && sha256sum -c "$pool"/*.sha256)
echo "$A" > log/upstream
echo "$B" > "$pool/fixed.sha"
python3.13 -m venv --without-pip py
python=$LAB/py/bin/python
(cd baseline && pip3 --python "$python" install -r tests/smoke/requirements.txt httpcore==1.0.9 anyio==4.16.0)
order=(1A 1B 2B 2A 3A 3B 4B 4A 5A 5B 6B 6A)
declare -A tree=([A]=baseline [B]=fixed)
for side in A B; do
    work=${tree[$side]}
    (cd "$work" && PYTHONPATH=tests/smoke:sdk/python "$python" -B "$LAB/controls/ownership.py") > "$pool/ownership-$work.json"
done
for tag in "${order[@]}"; do
    side=${tag:1}
    (cd "${tree[$side]}" && PYTHONPATH=tests/smoke:sdk/python "$python" -B "$LAB/controls/cancellation.py") > "$pool/cancel-${tag:0:1}-$side.jsonl"
done
```

对照归档中的 `cancellation` 和 `ownership` 记录，核对 `requests_at_server`、`expired` 和 `failed_boundaries`。
仅在 A 构建一次网关。
如果二进制文件的摘要不同，归档驱动会拒绝执行。
新构建的版本需要单独记录和比较。保留归档输入原样。

```bash
(cd baseline && CARGO_TARGET_DIR="$PWD/target" cargo +1.99.0 build --locked --release -p nexis-gateway --bin nexis-gateway)
gateway=target/release/nexis-gateway
echo "e61e5b853190e7f6d0ff767da708cc8c50a1c15a113050a1b49fea7156626e8e  baseline/$gateway" | sha256sum -c -
install -Dm755 "baseline/$gateway" "fixed/$gateway"
for name in smoke-A smoke-B "${order[@]/#/trial-}"; do
    systemd-run --user --scope --quiet -p Delegate=yes "$python" -B "$LAB/controls/run_trial.py" "$name" > "log/driver/$name.log" 2>&1
done
```

驱动为两次短时试验选择 `--smoke`。每次预热两秒，测量五秒。
两个组各限 4 GiB 内存，禁用交换空间。
驱动识别出网关进程前，客户端与网关共享两核 CPU 配额。
保留 `$LAB/log/pool` 下的报告、限制和日志，以及 `$LAB/log/driver` 下的驱动输出。
如果试验失败，保留目录以供排查。
确认 `readback.checks` 八项均为真，槽位结果共 160 个，且新客户端收到 HTTP 200。

## 内存模式下的房间分页

两轮试验都未达到考虑变更索引的条件。
房间数为 16,384 时，受邀读者的请求耗时中位数须同时达到 1 毫秒和 10 个房间时的 5 倍。
两轮中位数分别为 0.478 毫秒和 0.740 毫秒，分别是同轮 10 个房间时的 1.3937 倍和 2.0043 倍。
这些合成请求无法定位瓶颈、预测生产环境延迟或解释 PostgreSQL 和 QP-1 的结果。

两轮试验相互独立，每轮都用提交 `d6d4b1c978762d961d29b465b7ce1b26fed56938` 的同一份发布版二进制文件启动新的网关进程。
在共享主机上，Python 3.13.5 客户端与网关共用一个控制组，配额为 `CPUQuota=250%`，内存上限为 `1400M`。
客户端在一条回环 HTTP/1.1 连接上串行发送请求。
计时从提交请求开始，到读完响应的最后一个字节结束。客户端随后解码并校验响应。

每格依次列出第一轮和第二轮的耗时中位数，单位为毫秒。
三个角色都在通过身份验证后请求 `GET /v1/rooms?limit=100&offset=0`。
所有者能看到全部房间，受邀读者能看到两个房间，未受邀用户看不到任何房间。

| 房间数 | 受邀读者 | 所有者 | 未受邀用户 | `/health` |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.343 / 0.369 | 0.379 / 0.417 | 0.344 / 0.414 | 0.284 / 0.262 |
| 2,048 | 0.356 / 0.376 | 0.558 / 0.503 | 0.391 / 0.354 | 0.351 / 0.303 |
| 16,384 | 0.478 / 0.740 | 1.710 / 0.861 | 0.544 / 0.525 | 0.281 / 0.281 |
| 65,536 | 2.203 / 2.192 | 6.726 / 6.512 | 2.520 / 1.872 | 0.260 / 0.393 |

其余四种场景均由所有者请求。每页 1 条时读取首页、末页和末页后的空页，每页 1,000 条时读取首页。
每轮在每种房间规模下，每个场景先预热 2 次，再测量 20 次。
两轮共测量 1,120 次分页请求和 160 次健康检查。所有测量请求和 128 次预热请求均通过校验。
客户端检查状态码、连接复用、总数、分页条数、可见性、元数据、房间 ID 唯一性以及无写入期间的位置稳定性。

我们在新的检出目录中又按下述步骤复测两次。归档将这两轮保存在 `documentation_replay`，与最初的 `trials` 分开。
16,384 个房间时，受邀读者的中位数为 0.628 和 0.530 毫秒，分别是 10 个房间时的 0.4824 倍和 0.7684 倍。
复测的 1,280 次测量请求全部通过。10 个房间时的中位数在两轮之间有波动，直接影响比值。

[试验归档](/benchmarks/room-page-pilot.json.gz)包含试验范围、驱动脚本、摘要值和逐次计时。
在 Linux 上，从完整仓库的根目录沿用前文的 `$LAB` 设置和 `d6d4b1c` 基线。
提取驱动脚本。

```bash
set -euo pipefail
set -C
"$LAB/py/bin/python" - "$LAB/memory_pages.py" <<'PY'
import gzip, hashlib, json, pathlib, sys
with gzip.open("docs/public/benchmarks/room-page-pilot.json.gz") as archive:
    driver = json.load(archive)["driver"]
source = driver["text"].encode()
if hashlib.sha256(source).hexdigest() != driver["sha256"]:
    sys.exit("Driver digest mismatch")
with pathlib.Path(sys.argv[1]).open("xb") as target:
    target.write(source)
PY
cat "$LAB/memory_pages.py"
```

审阅驱动脚本后，再运行两轮试验。

```bash
for trial in 1 2
do
  systemd-run --user --scope --quiet -p CPUQuota=250% -p CPUWeight=60 \
    -p MemoryMax=1400M -p MemorySwapMax=0 \
    env PYTHONPATH="$LAB/baseline/tests/smoke" "$LAB/py/bin/python" -B \
    "$LAB/memory_pages.py" "$LAB/baseline/target/release/nexis-gateway" > "$LAB/pages-$trial.jsonl"
done
```
