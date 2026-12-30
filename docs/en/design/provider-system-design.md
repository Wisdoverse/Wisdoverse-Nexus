# Provider System Design

The provider system abstracts multiple LLM vendors behind a unified interface.

Core goals:

- Pluggable provider adapters.
- Runtime provider selection and fallback.
- Consistent request and response contracts.

## Default provider selection

The first registration in an empty `ProviderRegistry` becomes the default.
Selecting an unknown name returns an error and preserves the previous choice.
Registering a replacement under the selected name updates the next lookup.
The environment constructor honors an explicit `NEXIS_DEFAULT_PROVIDER`.
If that name has no registration, lookup returns `None`. Without an explicit
selection, it chooses the first configured provider in the order OpenAI,
Anthropic, then mock. The registry health map reports registration only.

Previously, selection could hold a read lock on the provider map while
waiting to change the default. A queued registration then blocked a second
map reader that already held the default name. Each operation waited for
another. The registry now stores both fields under one lock. Each operation
finishes its state changes or clones its result before releasing that guard,
without waiting on a second lock. Provider calls occur after lookup.

Run `cargo test --locked -p nexis-ai registry::tests` to check the queued
operations, including replacement and failed selection.

## Streaming generation

The Rust OpenAI, Anthropic and Gemini adapters submit one generation request to the configured endpoint. Configure its final URL. Streaming requests disable HTTP redirects, automatic HTTP retries and server-sent event reconnection. The adapters require HTTP 200 and the `text/event-stream` media type. Dropping the stream releases the response.

The `nexis_ai` OpenAI and Anthropic adapters send the request on the first poll, while the other four adapters use a background task.

Reuse a provider for repeated calls on one Tokio runtime to keep connections warm. For independent runtimes, construct a provider for each. Shutting down one runtime then leaves the other provider’s in-flight response intact.

| Rust adapter | Successful completion |
| --- | --- |
| `nexis_ai::OpenAIProvider` | `[DONE]` |
| `nexis_mcp::OpenAIProvider` | `[DONE]` or a choice with a finish reason |
| `nexis_ai::AnthropicProvider` | A `message_stop` payload |
| `nexis_mcp::AnthropicProvider` | A named `message_stop` event |
| Gemini in either crate | A candidate with a finish reason, after its text parts |

Each adapter yields text deltas in order. A successful terminal event yields one `Done`. A payload decoding error or a reported provider error yields one error. If the response ends before completion, the adapter yields one transport error. The adapter releases the response before delivering the terminal item and ends the stream without waiting for the server to disconnect.

The two public Gemini types share one transport implementation. Downstream crates can still implement a local trait separately for each type. A terminal Gemini candidate can omit its content. The room assistant uses a separate gateway adapter with its own token accounting. [Room assistant contract](../guides/room-agent.md) · [Anthropic event types](https://platform.claude.com/docs/en/build-with-claude/streaming) · [Gemini response fields](https://ai.google.dev/api/generate-content#Candidate)

The stream starts open with zero terminal items. A delta or metadata keeps it open. The first terminal outcome closes it and increments one terminal counter. A closed stream emits nothing. These transitions preserve a total of one terminal item for a closed stream. Z3 also finds a counterexample for appending `Done` after an error. [Executable stream model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/provider_stream_terminal.smt2)

## JSON request retries

For regular generation, the `nexis_ai` OpenAI and Anthropic adapters omit the
`stream` field. For streaming generation, both adapters set it to `true`.
For a regular request, a non-success response returns its HTTP status and
raw response body. If reading the body fails, the error shows
`<unable to read body>`.

`HttpJsonProvider` and `OpenAIEmbeddingProvider` retry transport errors and
HTTP 5xx responses. Only the embedding adapter also retries HTTP 429.
Other HTTP errors and decode errors return immediately. `HttpJsonProvider`
decodes successful responses after the retry loop.
Both adapters start with three retries and a 200 ms base delay by default.

With a retry limit of `n`, the first attempt starts at zero retries.
Each retry increments the counter only while it is below `n`.
This bounds the loop at `n + 1` attempts.
The delay multiplier doubles from one and stops at `u32::MAX`.
The duration and reported attempt count saturate at their type limits.
The final error includes the last failed response or transport error.

The limit applies to one request path. If the JSON streaming endpoint
returns HTTP 404, the fallback generation request starts its own budget.
A queued task has a separate dispatch budget. The room assistant uses
its own gateway policy.

## OpenAI embeddings

A successful request returns one nonempty vector per input. The adapter checks every vector's width and places it at its reported index. Duplicate indices, missing rows, out-of-range indices and inconsistent widths produce a decode error. Callers receive the complete result in input order. An empty batch sends no request.

The explicit constructor sets the expected width for its default model. A different model on the request uses its own native width when known. A v3 model receives `dimensions` only for a configured width different from its native width. Older and unknown models omit that request field. Unknown models without an explicit width use the first returned vector as the width for that response. The empty-result and `dimension()` fallback is 1,536 when the width is unknown. [OpenAI embeddings request](https://developers.openai.com/api/reference/resources/embeddings/methods/create)

For `n` inputs there are `n` empty slots. Each accepted row fills one previously empty slot in range and preserves all other slots. After `n` accepted rows every slot is full. Placing the vectors takes linear time in the number of rows after JSON decoding. The model also exhibits the two-row duplicate that a count check and sort would accept. [Executable placement model](https://github.com/Wisdoverse/Wisdoverse-Nexus/blob/main/tests/models/embedding_batch_placement.smt2)
