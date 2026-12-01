import {
  createAgentRunController as createController,
  type AgentApi,
  type AgentView,
} from "@wisdoverse/nexus-room-agent";
import { agentApi } from "../../shared/api/agentApi";

export { canRetryAgent, initialAgentView, terminalRun } from "@wisdoverse/nexus-room-agent";
export type { AgentRun, AgentView } from "@wisdoverse/nexus-room-agent";

export function createAgentRunController(
  roomId: string,
  emit: (view: AgentView) => void,
  api: AgentApi = agentApi,
) {
  return createController(roomId, emit, api);
}
