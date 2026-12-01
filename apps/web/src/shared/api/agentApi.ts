import { createAgentApi } from "@wisdoverse/nexus-client-core";
import { httpClient } from "./httpClient";

export type {
  AgentRun,
  AgentRunEvent,
  InvokeAgentOptions,
  AgentCapabilities,
} from "@wisdoverse/nexus-client-core";

export const agentApi = createAgentApi(httpClient);
