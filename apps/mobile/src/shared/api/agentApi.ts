import { createAgentApi } from "@wisdoverse/nexus-room-agent";
import { httpClient } from "./httpClient";

export type {
  AgentRun,
  AgentRunEvent,
  InvokeAgentOptions,
  AgentCapabilities,
} from "@wisdoverse/nexus-room-agent";

export const agentApi = createAgentApi(httpClient);
