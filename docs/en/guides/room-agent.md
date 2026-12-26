# Governed room assistant evaluation

The default in-memory gateway and the optional single-tenant PostgreSQL profile support explicit human invocation. Clients can inspect sources, progress, answers and usage. They can retry an invocation or cancel a run. The automated local report has **158 passing cases/groups**, including 50 synthetic cases × three repetitions and external MCP/SDK/frontend consumers. Real-model answer quality and human pilot acceptance remain unqualified.

## Configuration and privacy

The assistant is disabled by default. Configure:

```sh
NEXIS_AGENT_ENABLED=true
OPENAI_API_BASE=http://127.0.0.1:11434/v1
OPENAI_DEFAULT_MODEL=<your-configured-model>
# Inject OPENAI_API_KEY through the deployment secret mechanism.
```

The loopback URL illustrates a local OpenAI-compatible server, not a tested model. Hosted endpoints require HTTPS. The supported provider must stream `/chat/completions`, include final `prompt_tokens`/`completion_tokens`, and end with `[DONE]`. Redirects, automatic model retries and model-selected tool calls are disabled. Set `NEXIS_AGENT_ENABLED=false` and restart to disable new runs. In PostgreSQL, authorized clients can still read and replay previously accepted invocations.

The provider receives the explicit question and selected room messages, including their identifiers and authors. Web/mobile show this disclosure before invocation. Use synthetic data until the model host, retention policy and cost profile are approved for an opt-in workspace. Private content and credentials must not enter public reports.

## Contract

Verify an externally issued JWT as in the [M1 guide](core-collaboration.md). All endpoints require current room access. Only human tokens can invoke; the invoker or room creator can cancel; current room members can observe the same run.

| Endpoint under `/v1/rooms/{room_id}` | Behavior |
| --- | --- |
| GET `/agents` | Named identity, enabled state, limits and provider data disclosure |
| POST `/agent-runs` | 202 acknowledgement for an explicit invocation; `clientRunId` is required |
| GET `/agent-runs/{run_id}` | Current answer, sources, usage, limits, trace and terminal failure code |
| GET `/agent-runs/{run_id}/events?after=0` | Ordered JSON event batches after the exclusive cursor; stop on terminal status |
| POST `/agent-runs/{run_id}/cancel` | Idempotent terminal cancellation; completed/failed runs remain terminal |
| POST `/mcp` | Stateless MCP `2025-03-26` initialize/list/read; only `room_history`, empty arguments |

Example request:

```json
{"clientRunId":"synthetic-request-1","prompt":"Summarize these messages","sourceMessageIds":[],"tool":"room_history","maxOutputTokens":1024,"deadlineMs":60000}
```

Empty source IDs select the latest 20 messages. Explicit IDs must belong to this room without duplicates. The gateway rejects an unsupported tool or foreign source before model dispatch.

Keep the key after a lost acknowledgement. Reusing it with the same actor, room and payload returns the accepted run. Changing the payload returns 409. Terminal runs and their retry keys expire one hour after the terminal transition. The in-memory profile loses them on restart.

With PostgreSQL, the gateway commits the run before returning 202. After a crash, read the original run ID or retry the same invocation. The response includes the last committed answer, usage and events. An interrupted run ends as `failed` with `errorCode: "AGENT_INTERRUPTED"`. Its terminal event follows the last committed cursor. To request another answer, explicitly submit a new invocation. The Web and mobile clients keep partial output visible.

A storage outage can produce 503 on invocation or observation. Once readiness returns, retry with the same key or cursor. The room assistant has read-only access to room sources.

See the served `/openapi.json`, canonical JSON in `crates/nexis-gateway/src/router/openapi.json`, and [ADR-009](../architecture/adr/009-governed-room-agent.md) for budgets, failure behavior and privacy limitations. TypeScript uses `invokeAgent`/`observeAgentRun`; Python uses `invoke_agent`/`observe_agent_run`. A terminal event gives the state; read the run for the complete result. The gateway continues a run after client polling stops.
All clients poll once per second by default.
Rate-limited observation requests honor `Retry-After` within the client observation budget.

Web and mobile use the same controller for polling, retry, cancellation and access revocation.
Each app sends requests through its own authenticated HTTP client.
The controller test suite runs through the public entity API of each app.
M2 runs each app's `smoke/agent.test.ts` with its own Vitest smoke config.
Both entry points run the shared client-core scenario with their app's rooms API, session access, agent API and controller.

## Reproduction and evidence

```sh
python -m venv .venv-smoke
.venv-smoke/bin/pip install -r tests/smoke/m2_requirements.txt
pnpm install --frozen-lockfile --ignore-scripts
NEXIS_SMOKE_PYTHON=.venv-smoke/bin/python bash scripts/m2_smoke.sh
cargo test --locked -p nexis-gateway agent_runs --lib
pnpm --filter @wisdoverse/nexus-web exec vitest run src/entities/agent-run
pnpm --filter @wisdoverse/nexus-mobile exec vitest run src/entities/agent-run
```

The isolated run creates synthetic identities and ephemeral credentials, starts a separate loopback HTTP/SSE provider, validates run schemas and executes both SDKs and actual Web/mobile API/controller code. `artifacts/m2/summary.json` retains case counts, repeats, tested base revision, binary/source digests and pass/fail outcomes. Public CI must qualify the final proposed revision; local worktree evidence alone does not qualify a merge/release. Frontend transport tests do not replace native-device or browser accessibility acceptance.

`tests/evaluation/room-agent-v1.json` pins the synthetic rubric and categories. The fixture's fixed response and usage verify delivery and enforcement, not natural-language quality. Additional checks cover provider EOF/missing usage, forbidden tool requests, lost acknowledgement, revocation during pending headers, cancellation, cursor ordering and an independent `mcp==1.12.4` HTTP consumer. MCP support is the documented subset, not a claim of full conformance.

For real-provider smoke, configure the actual gateway model at runtime, obtain a scoped evaluation JWT, and explicitly opt in to `tests/smoke/real_provider.py` using its documented runtime variables. No real provider or paid request is part of CI. Do not mark M2 complete until real-provider configuration, scoped answer evaluation and reviewer/pilot decisions have linked evidence. The PostgreSQL evaluation adds a separate recovery drill for retained agent state. Human-approved writes belong to M4. [Deployment and recovery](durable-rooms.md)

### Local real-model observation on 2026-11-29

At `00b30dc7`, the Python client polled every 200 ms and received HTTP 429 after event cursor 53 under the default gateway limit.
At `a938acb1`, the same model completed the synthetic blue-cover task through the Python SDK, gateway and a loopback llama.cpp server. The answer contained the correct decision and the source message ID. The run took 9,470 ms and reported 193 input tokens, 52 output tokens, 141 output bytes and one authorized tool read. Room cleanup succeeded.

The server used two CPUs, a 2,048-token context and Qwen2.5-1.5B-Instruct Q4_K_M. The provider image digest was `sha256:d69b6baeb6a14f7a40a87154ab98dd76bf043656321c533121d6bd6e9f515cf3`. The model SHA-256 was `6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e`. The token rates were zero for local inference. Hardware cost was unmeasured. This one request covers transport, grounding on one fact, and usage reporting. Broader answer quality and human review remain open. [Model revision](https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/tree/91cad51170dc346986eccefdc2dd33a9da36ead9)
