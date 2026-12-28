export { testSearchResponses } from "./search";
export { testAgentSmoke } from "./agent-smoke";
export { testMessageHistory } from "./history";

import type {
  AgentCapabilities,
  AgentRun,
  AgentView,
} from "../src";

type Vitest = Pick<typeof import("vitest"), "describe" | "expect" | "it" | "vi">;
type Controller = Pick<typeof import("../src"), "canRetryAgent" | "createAgentRunController">;

const capabilities: AgentCapabilities = {
  contractVersion: "1.0",
  agentId: "assistant",
  agentName: "Room Assistant",
  enabled: true,
  contextMessageLimit: 20,
  maxOutputTokens: 4096,
  maxToolCalls: 1,
  provider: "openai-compatible",
  disclosure: "Synthetic test",
};
const completed: AgentRun = {
  contractVersion: "1.0",
  id: "run-1",
  roomId: "room-1",
  invokedBy: "owner",
  agentId: "assistant",
  agentName: "Room Assistant",
  traceId: "trace-1",
  status: "completed",
  answer: "private answer",
  sourceMessageIds: ["message-1"],
  usage: { inputTokens: 10, outputTokens: 3, outputBytes: 14, toolCalls: 1 },
  maxOutputTokens: 1024,
  maxOutputBytes: 1024,
  deadlineMs: 60000,
  createdAt: 1,
  finishedAt: 2,
  latencyMs: 1,
  errorCode: null,
  events: [],
};
const running: AgentRun = {
  ...completed,
  status: "running",
  answer: "partial answer",
  finishedAt: null,
  latencyMs: null,
};
const interrupted: AgentRun = {
  ...running,
  status: "failed",
  finishedAt: 2,
  latencyMs: 1,
  errorCode: "AGENT_INTERRUPTED",
};

export function testAgentRunController(
  { describe, expect, it, vi }: Vitest,
  { canRetryAgent, createAgentRunController }: Controller,
) {
  const port = () => ({
    capabilities: vi.fn().mockResolvedValue(capabilities),
    invoke: vi.fn().mockResolvedValue(running),
    read: vi.fn().mockResolvedValue(completed),
    cancel: vi.fn().mockResolvedValue(completed),
  });

  describe("room assistant observation and recovery", () => {
    it("reuses the request identity after losing the invocation acknowledgement", async () => {
      const api = port();
      api.invoke
        .mockRejectedValueOnce(new Error("acknowledgement lost"))
        .mockResolvedValueOnce(interrupted);
      const views: AgentView[] = [];
      const controller = createAgentRunController(
        "room-1",
        (view) => views.push(view),
        api,
      );
      await controller.initialize();
      await controller.invoke("Summarize this room");
      expect(views.at(-1)?.error).toContain("Retry");
      expect(canRetryAgent(views.at(-1)!)).toBe(true);
      await controller.retry();
      expect(api.invoke).toHaveBeenCalledTimes(2);
      expect(api.invoke.mock.calls[0][1]).toEqual(api.invoke.mock.calls[1][1]);
      expect(views.at(-1)).toMatchObject({ run: interrupted, busy: false });
      expect(views.at(-1)?.error).toContain("Ask again");
      expect(canRetryAgent(views.at(-1)!)).toBe(false);
      await controller.retry();
      expect(api.invoke).toHaveBeenCalledTimes(2);
      expect(api.read).not.toHaveBeenCalled();

      await controller.invoke("Summarize this room");
      expect(api.invoke.mock.calls[2][1].clientRunId).not.toBe(
        api.invoke.mock.calls[0][1].clientRunId,
      );
      controller.dispose();
    });

    it("keeps the accepted run and partial answer when storage is unavailable", async () => {
      const api = port();
      api.read
        .mockRejectedValueOnce({
          response: { status: 503, data: { code: "AGENT_STORAGE_UNAVAILABLE" } },
        })
        .mockResolvedValueOnce(interrupted);
      const emit = vi.fn();
      const controller = createAgentRunController("room-1", emit, api);
      await controller.invoke("Summarize");
      expect(emit.mock.lastCall?.[0]).toMatchObject({ run: running, busy: false });
      expect(emit.mock.lastCall?.[0].error).toContain("storage");
      expect(canRetryAgent(emit.mock.lastCall![0])).toBe(true);

      await controller.retry();
      expect(api.invoke).toHaveBeenCalledTimes(1);
      expect(api.read.mock.calls.map((call) => call[1])).toEqual([running.id, running.id]);
      expect(emit.mock.lastCall?.[0]).toMatchObject({ run: interrupted, busy: false });
      expect(canRetryAgent(emit.mock.lastCall![0])).toBe(false);
      controller.dispose();
    });

    it.each([
      ["retry", "AGENT_RUN_NOT_FOUND"],
      ["cancel", "ROOM_NOT_FOUND"],
    ] as const)("clears an erased run from %s and allows a new question", async (action, code) => {
      const api = port();
      api.read.mockRejectedValueOnce({
        response: { status: 503, data: { code: "AGENT_STORAGE_UNAVAILABLE" } },
      });
      const emit = vi.fn();
      const controller = createAgentRunController("room-1", emit, api);
      await controller.initialize();
      await controller.invoke("Summarize");
      expect(emit.mock.lastCall?.[0].run).toBe(running);

      const endpoint = action === "retry" ? api.read : api.cancel;
      endpoint.mockRejectedValueOnce({ response: { status: 404, data: { code } } });
      await controller[action]();
      const erased = emit.mock.lastCall![0];
      expect(erased).toMatchObject({ run: null, busy: false, capabilities });
      expect(erased.error).toMatch(/expired or was deleted/);
      expect(canRetryAgent(erased)).toBe(false);

      await controller.retry();
      expect(api.invoke).toHaveBeenCalledTimes(1);
      expect(api.capabilities).toHaveBeenCalledTimes(1);
      await controller.invoke("A new question");
      expect(api.invoke.mock.calls[1][1].clientRunId).not.toBe(
        api.invoke.mock.calls[0][1].clientRunId,
      );
      controller.dispose();
    });

    it("clears cached private output and capabilities when room permission is revoked", async () => {
      const api = port();
      const views: AgentView[] = [];
      const controller = createAgentRunController(
        "room-1",
        (view) => views.push(view),
        api,
      );
      await controller.initialize();
      api.read
        .mockRejectedValueOnce(new Error("observation interrupted"))
        .mockRejectedValueOnce({
          response: { status: 403, data: { code: "AGENT_ACCESS_DENIED" } },
        });
      await controller.invoke("Summarize");
      expect(views.at(-1)?.run?.answer).toBe(running.answer);
      await controller.retry();
      expect(views.at(-1)?.run).toBeNull();
      expect(views.at(-1)?.capabilities).toBeNull();
      expect(views.at(-1)?.error).toContain("access");
      await controller.retry();
      expect(api.invoke).toHaveBeenCalledTimes(1);
      expect(api.capabilities).toHaveBeenCalledTimes(2);
      controller.dispose();
    });

    it("recovers a failed capability fetch, including a null transport error", async () => {
      const api = port();
      api.capabilities.mockRejectedValueOnce(null);
      const views: AgentView[] = [];
      const controller = createAgentRunController(
        "room-1",
        (view) => views.push(view),
        api,
      );
      await controller.initialize();
      await controller.retry();
      expect(views.at(-1)?.capabilities?.enabled).toBe(true);
      expect(views.at(-1)?.error).toBeNull();
      controller.dispose();
    });

    it("paces snapshots and keeps the accepted run during rate limiting", async () => {
      vi.useFakeTimers();
      const api = port();
      const running = { ...completed, status: "running" };
      api.invoke.mockResolvedValue(running);
      api.read.mockResolvedValueOnce(running).mockRejectedValueOnce({
        response: { status: 429, data: { error: { retry_after: 3 } } },
      });
      const emit = vi.fn();
      const controller = createAgentRunController("room-1", emit, api);
      try {
        const pending = controller.invoke("Summarize");
        await vi.advanceTimersByTimeAsync(999);
        expect(api.read).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(1);
        expect(api.read).toHaveBeenCalledTimes(2);
        await vi.advanceTimersByTimeAsync(2999);
        expect(api.read).toHaveBeenCalledTimes(2);
        expect(emit.mock.lastCall?.[0]).toMatchObject({ run: running, error: null });
        await vi.advanceTimersByTimeAsync(1);
        await pending;
        expect(api.read).toHaveBeenCalledTimes(3);
        expect(api.invoke).toHaveBeenCalledTimes(1);
        expect(emit.mock.lastCall?.[0]).toMatchObject({ run: completed, busy: false });
      } finally {
        controller.dispose();
        vi.useRealTimers();
      }
    });

    it("stops rate-limited observation at its deadline", async () => {
      vi.useFakeTimers();
      const api = port();
      api.read.mockRejectedValue({
        response: { status: 429, headers: { "retry-after": "120" } },
      });
      const emit = vi.fn();
      const controller = createAgentRunController("room-1", emit, api);
      try {
        const pending = controller.invoke("Summarize");
        await vi.advanceTimersByTimeAsync(65000);
        await pending;
        expect(api.read).toHaveBeenCalledTimes(1);
        expect(api.read.mock.calls[0][2].aborted).toBe(true);
        expect(emit.mock.lastCall?.[0]).toMatchObject({ busy: false });
      } finally {
        controller.dispose();
        vi.useRealTimers();
      }
    });

    it("ignores late results from a disposed room and releases the observation signal", async () => {
      const api = port();
      let resolve!: (run: AgentRun) => void;
      api.invoke.mockImplementation(
        () =>
          new Promise<AgentRun>((done) => {
            resolve = done;
          }),
      );
      const emit = vi.fn();
      const controller = createAgentRunController("room-1", emit, api);
      const pending = controller.invoke("Summarize");
      const count = emit.mock.calls.length;
      controller.dispose();
      expect(api.invoke.mock.calls[0][2].aborted).toBe(true);
      resolve(completed);
      await pending;
      expect(emit).toHaveBeenCalledTimes(count);
      expect(api.read).not.toHaveBeenCalled();
    });
  });
}
