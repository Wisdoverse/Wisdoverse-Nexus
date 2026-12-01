import { describe, expect, it, vi } from "vitest";
import { testAgentRunController } from "@wisdoverse/nexus-room-agent/testing";
import { canRetryAgent, createAgentRunController } from "..";

testAgentRunController({ describe, expect, it, vi }, { canRetryAgent, createAgentRunController });
