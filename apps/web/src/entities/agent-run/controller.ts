import {
  createAgentRunController as createController,
  type AgentApi,
  type AgentView,
} from "@wisdoverse/nexus-client-core";
import { agentApi } from "../../shared/api/agentApi";

export { canRetryAgent, initialAgentView, terminalRun } from "@wisdoverse/nexus-client-core";
export type { AgentRun, AgentView } from "@wisdoverse/nexus-client-core";

export function createAgentRunController(
  roomId: string,
  emit: (view: AgentView) => void,
  api: AgentApi = agentApi,
) {
  return createController(roomId, emit, api);
}
