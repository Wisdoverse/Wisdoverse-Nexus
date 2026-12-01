import type { AgentCapabilities, AgentRun, InvokeAgentOptions } from "./types";

interface AgentHttpClient {
  get<T>(
    url: string,
    params?: Record<string, unknown>,
    options?: { signal?: AbortSignal },
  ): Promise<{ data: T }>;
  post<T>(
    url: string,
    data?: unknown,
    options?: { signal?: AbortSignal },
  ): Promise<{ data: T }>;
}

const base = (roomId: string) => `/rooms/${encodeURIComponent(roomId)}`;
export function createAgentApi(httpClient: AgentHttpClient) {
  return {
    async capabilities(
      roomId: string,
      signal: AbortSignal,
    ): Promise<AgentCapabilities> {
      return (
        await httpClient.get<AgentCapabilities>(
          `${base(roomId)}/agents`,
          undefined,
          { signal },
        )
      ).data;
    },
    async invoke(
      roomId: string,
      command: InvokeAgentOptions,
      signal: AbortSignal,
    ): Promise<AgentRun> {
      return (
        await httpClient.post<AgentRun>(`${base(roomId)}/agent-runs`, command, {
          signal,
        })
      ).data;
    },
    async read(
      roomId: string,
      runId: string,
      signal: AbortSignal,
    ): Promise<AgentRun> {
      return (
        await httpClient.get<AgentRun>(
          `${base(roomId)}/agent-runs/${encodeURIComponent(runId)}`,
          undefined,
          { signal },
        )
      ).data;
    },
    async cancel(
      roomId: string,
      runId: string,
      signal: AbortSignal,
    ): Promise<AgentRun> {
      return (
        await httpClient.post<AgentRun>(
          `${base(roomId)}/agent-runs/${encodeURIComponent(runId)}/cancel`,
          {},
          { signal },
        )
      ).data;
    },
  };
}

export type AgentApi = ReturnType<typeof createAgentApi>;
