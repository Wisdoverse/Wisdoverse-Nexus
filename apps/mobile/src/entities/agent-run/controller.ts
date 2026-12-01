import {
  agentApi,
  type AgentRun,
  type AgentCapabilities,
  type InvokeAgentOptions,
} from "../../shared/api/agentApi";
export type { AgentRun } from "../../shared/api/agentApi";
export interface AgentView {
  capabilities: AgentCapabilities | null;
  run: AgentRun | null;
  busy: boolean;
  error: string | null;
  retryable: boolean;
}
export const initialAgentView: AgentView = {
  capabilities: null,
  run: null,
  busy: false,
  error: null,
  retryable: false,
};
export const terminalRun = (run: AgentRun) =>
  ["completed", "failed", "cancelled"].includes(run.status);
export const canRetryAgent = ({ busy, error, retryable, run }: AgentView) =>
  !busy && !!error && retryable && (!run || !terminalRun(run));
const messages: Record<string, string> = {
  AGENT_DISABLED: "The assistant is not enabled for this workspace.",
  AGENT_ACCESS_DENIED: "You no longer have access to this room.",
  AGENT_CAPACITY_EXCEEDED: "The assistant is busy. Try again shortly.",
  AGENT_BUDGET_EXCEEDED: "This run reached its output or context limit.",
  AGENT_PROVIDER_FAILED: "The model could not complete this request.",
  AGENT_TIMEOUT: "The assistant reached its time limit.",
  AGENT_INTERRUPTED: "This run was interrupted. Ask again to start a new run.",
  AGENT_STORAGE_UNAVAILABLE: "The assistant's storage is temporarily unavailable.",
  INVALID_AGENT_REQUEST: "Check the question and request limits.",
  AGENT_UNSUPPORTED_TENANCY:
    "The assistant is unavailable in this deployment mode.",
  AGENT_RETRY_CONFLICT: "This retry differs from the original request.",
  AGENT_TOOL_DENIED: "This tool is not permitted.",
};
const pollMs = 1000;
const observationTimeoutMs = 65000;
type AgentError = {
  response?: {
    status?: number;
    headers?: Record<string, unknown>;
    data?: { code?: string; error?: { retry_after?: number } };
  };
};

function retryDelay(error: AgentError["response"]): number {
  // Cross-origin browser clients can read the gateway's JSON fallback.
  const value = String(
    error?.headers?.["retry-after"] ?? error?.data?.error?.retry_after ?? "",
  ).trim();
  const retryMs = /^\d+$/.test(value)
    ? Number(value) * 1000
    : Date.parse(value) - Date.now();
  return Math.min(observationTimeoutMs, Math.max(pollMs, retryMs || 0));
}

function sleep(signal: AbortSignal, delayMs: number): Promise<void> {
  return new Promise((resolve, reject) => {
    const abort = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", abort);
      reject(new Error("Observation stopped"));
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, delayMs);
    signal.addEventListener("abort", abort, { once: true });
    if (signal.aborted) abort();
  });
}
export function createAgentRunController(
  roomId: string,
  emit: (view: AgentView) => void,
  api = agentApi,
) {
  let view: AgentView = { ...initialAgentView };
  let revision = 0;
  let disposed = false;
  let active: AbortController | null = null;
  let lastRequest: InvokeAgentOptions | null = null;
  const publish = (patch: Partial<AgentView>) => {
    if (!disposed) {
      view = { ...view, ...patch };
      emit(view);
    }
  };
  const publishRun = (run: AgentRun) =>
    publish({
      run,
      busy: !terminalRun(run),
      error: run.errorCode
        ? (messages[run.errorCode] ??
          "The assistant could not complete this request.")
        : null,
      retryable: false,
    });
  const begin = () => {
    active?.abort();
    active = new AbortController();
    return { stamp: ++revision, signal: active.signal };
  };
  const current = (stamp: number) => !disposed && revision === stamp;
  function fail(error: unknown, stamp: number) {
    if (!current(stamp)) return;
    const response = (error as AgentError | null)?.response;
    if (response?.status === 404 && view.run) {
      lastRequest = null;
      publish({
        run: null,
        busy: false,
        error: "This run has expired or was deleted.",
        retryable: false,
      });
      return;
    }
    const denied = response?.status === 401 || response?.status === 403;
    if (denied) lastRequest = null;
    publish({
      busy: false,
      retryable: true,
      error:
        messages[response?.data?.code ?? ""] ??
        (denied
          ? "Your session or room access has changed."
          : "Connection interrupted. Retry to recover the same request."),
      ...(denied ? { run: null, capabilities: null } : {}),
    });
  }
  async function watch(runId: string, stamp: number, signal: AbortSignal) {
    const observer = new AbortController();
    const stop = () => observer.abort();
    signal.addEventListener("abort", stop, { once: true });
    if (signal.aborted) stop();
    const timeout = setTimeout(stop, observationTimeoutMs);
    try {
      while (current(stamp) && !observer.signal.aborted) {
        let run: AgentRun;
        try {
          run = await api.read(roomId, runId, observer.signal);
        } catch (error) {
          const response = (error as AgentError | null)?.response;
          if (response?.status !== 429) throw error;
          await sleep(observer.signal, retryDelay(response));
          continue;
        }
        if (!current(stamp)) return;
        if (observer.signal.aborted) break;
        publishRun(run);
        if (terminalRun(run)) return;
        await sleep(observer.signal, pollMs);
      }
      if (current(stamp)) throw new Error("Observation stopped");
    } finally {
      clearTimeout(timeout);
      signal.removeEventListener("abort", stop);
    }
  }
  async function start(request: InvokeAgentOptions) {
    const { stamp, signal } = begin();
    lastRequest = request;
    publish({ busy: true, error: null, retryable: false, run: null });
    try {
      const run = await api.invoke(roomId, request, signal);
      if (!current(stamp)) return;
      publishRun(run);
      if (!terminalRun(run)) await watch(run.id, stamp, signal);
    } catch (error) {
      fail(error, stamp);
    }
  }
  async function initialize() {
    const { stamp, signal } = begin();
    publish({ busy: true, error: null, retryable: false });
    try {
      const capabilities = await api.capabilities(roomId, signal);
      if (current(stamp)) publish({ capabilities, busy: false });
    } catch (error) {
      fail(error, stamp);
    }
  }
  return {
    initialize,
    async invoke(prompt: string) {
      await start({
        clientRunId: `client_${Date.now()}_${Math.random().toString(36).slice(2)}_${Math.random().toString(36).slice(2)}`,
        prompt,
        sourceMessageIds: [],
        tool: "room_history",
        maxOutputTokens: 1024,
        deadlineMs: 60000,
      });
    },
    async retry() {
      if (!canRetryAgent(view)) return;
      if (!view.run && lastRequest) {
        await start(lastRequest);
        return;
      }
      if (view.run) {
        const id = view.run.id;
        const { stamp, signal } = begin();
        publish({ busy: true, error: null, retryable: false });
        try {
          await watch(id, stamp, signal);
        } catch (error) {
          fail(error, stamp);
        }
      } else {
        await initialize();
      }
    },
    async cancel() {
      if (!view.run) return;
      const id = view.run.id;
      const { stamp, signal } = begin();
      try {
        const run = await api.cancel(roomId, id, signal);
        if (current(stamp)) publishRun(run);
      } catch (error) {
        fail(error, stamp);
      }
    },
    dispose() {
      disposed = true;
      revision++;
      active?.abort();
    },
  };
}
