export interface SearchResult {
  id: string;
  type: "message" | "room" | "member";
  title: string;
  snippet?: string;
  roomId?: string;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isLegacyResult(value: unknown): value is SearchResult {
  return (
    isRecord(value) &&
    typeof value.id === "string" &&
    (value.type === "message" ||
      value.type === "room" ||
      value.type === "member") &&
    typeof value.title === "string" &&
    (value.snippet === undefined || typeof value.snippet === "string") &&
    (value.roomId === undefined || typeof value.roomId === "string")
  );
}

function parseMessageHit(value: unknown): SearchResult {
  if (!isRecord(value)) {
    throw new Error("Invalid search result");
  }

  const { id, score, content, room_id: roomId } = value;
  if (
    typeof id !== "string" ||
    !uuid.test(id) ||
    !Number.isFinite(score) ||
    typeof content !== "string" ||
    (roomId !== undefined && (typeof roomId !== "string" || !uuid.test(roomId)))
  ) {
    throw new Error("Invalid search result");
  }

  return {
    id,
    type: "message",
    title: content,
    ...(roomId === undefined ? {} : { roomId }),
  };
}

export function parseSearchResults(data: unknown): SearchResult[] {
  if (Array.isArray(data)) {
    const results: unknown[] = [...data];
    if (results.every(isLegacyResult)) {
      return results;
    }
  }

  if (
    isRecord(data) &&
    typeof data.query === "string" &&
    Array.isArray(data.results) &&
    data.total === data.results.length
  ) {
    return Array.from(data.results, parseMessageHit);
  }

  throw new Error("Invalid search response");
}

export function searchErrorMessage(
  status: number | undefined,
  data: unknown,
): string {
  return status === 503 && isRecord(data) && data.code === "SEARCH_UNAVAILABLE"
    ? "Search is not configured"
    : "Search failed";
}

export interface SearchState {
  query: string;
  results: SearchResult[];
  loading: boolean;
  error: string | null;
  search: (query: string, limit?: number) => Promise<void>;
}

export function createSearchState(
  request: (query: string, limit?: number) => Promise<{ data: SearchResult[] }>,
  set: (update: Partial<SearchState>) => void,
  describeError: (error: unknown) => string,
): SearchState {
  let latest: symbol | undefined;

  return {
    query: "",
    results: [],
    loading: false,
    error: null,

    async search(query, limit) {
      const token = Symbol();
      latest = token;
      set({ query, results: [], loading: true, error: null });

      let response: { data: SearchResult[] };
      try {
        response = await request(query, limit);
      } catch (error) {
        if (latest === token) {
          set({ error: describeError(error), loading: false });
        }
        return;
      }

      if (latest === token) {
        set({ results: response.data, loading: false });
      }
    },
  };
}
