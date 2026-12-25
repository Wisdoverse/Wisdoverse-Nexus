# Wisdoverse Nexus Web App

React + Vite client for Wisdoverse Nexus.

## Requirements

- Node.js `24.x`
- pnpm `>=10.30.0`

## Development

Run from the repository root:

```bash
pnpm install --frozen-lockfile --ignore-scripts
pnpm --filter @wisdoverse/nexus-web dev
```

The app runs on `http://localhost:3000` and proxies API/WebSocket traffic to the
local gateway on `localhost:8080`.

## Verification

```bash
pnpm --filter @wisdoverse/nexus-web build
```

## Main Paths

| Path | Purpose |
| --- | --- |
| `index.html`, `src/main.tsx` | Vite entry page and React bootstrap |
| `src/app/` | Router and providers |
| `src/pages/` | Route-level views |
| `src/features/` | Feature modules |
| `src/widgets/app-shell/` | Application shell and navigation |
| `src/shared/` | Shared API, styles, and WebSocket helpers |
