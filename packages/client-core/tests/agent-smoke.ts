import type { AgentApi, AgentView, createAgentRunController } from "../src";
import type { createSessionAccess } from "../src/session";

interface AgentSmokeAdapters {
  agentApi: Pick<AgentApi, "read">;
  configureSessionAccess: ReturnType<typeof createSessionAccess>["configureSessionAccess"];
  createAgentRunController(
    roomId: string,
    emit: (view: AgentView) => void,
  ): ReturnType<typeof createAgentRunController>;
  roomsApi: { create(name: string, topic: string): Promise<{ data: { id: string } }> };
}

export function testAgentSmoke(
  { expect, it, env }: Pick<typeof import("vitest"), "expect" | "it"> & {
    env: Record<string, string | undefined>;
  },
  { agentApi, configureSessionAccess, createAgentRunController, roomsApi }: AgentSmokeAdapters,
) {
  it.skipIf(!env.NEXIS_AGENT_SMOKE)(
    "explicitly invokes and observes a scoped run through the actual frontend API/controller",
    async () => {
      const token = env.NEXIS_SMOKE_TOKEN!;
      configureSessionAccess({
        getSnapshot: () => ({
          token,
          tenantId: null,
          isAuthenticated: true,
          needsRefresh: () => false,
        }),
        updateSession: () => {},
        logout: () => {},
      });
      const shared = await agentApi.read(
        env.NEXIS_AGENT_SHARED_ROOM!,
        env.NEXIS_AGENT_SHARED_RUN!,
        new AbortController().signal,
      );
      expect(shared.answer).toBe("Synthetic response 🦀");
      const { data: room } = await roomsApi.create(
        "frontend-agent-smoke",
        "synthetic",
      );
      const views: AgentView[] = [];
      const controller = createAgentRunController(room.id, (view) =>
        views.push(view),
      );
      try {
        await controller.initialize();
        expect(views.at(-1)?.capabilities?.enabled).toBe(true);
        await controller.invoke("Summarize this room");
        expect(views.at(-1)?.run?.status).toBe("completed");
        expect(views.at(-1)?.run?.answer).toBe(shared.answer);
        expect(views.at(-1)?.run?.usage.outputTokens).toBe(8);
        expect(views.at(-1)?.run?.traceId).toBeTruthy();
        expect(views.at(-1)?.busy).toBe(false);
        await controller.cancel();
        expect(views.at(-1)?.run?.status).toBe("completed");
      } finally {
        controller.dispose();
      }
    },
  );
}
