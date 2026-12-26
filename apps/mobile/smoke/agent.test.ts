import { expect, it } from "vitest";
import { testAgentSmoke } from "@wisdoverse/nexus-client-core/testing";
import { agentApi } from "../src/shared/api/agentApi";
import { createAgentRunController } from "../src/entities/agent-run";
import { configureSessionAccess } from "../src/shared/session/sessionAccess";
import { roomsApi } from "../src/shared/api/endpoints/rooms";

testAgentSmoke({ expect, it, env: process.env }, {
  agentApi,
  configureSessionAccess,
  createAgentRunController,
  roomsApi,
});
