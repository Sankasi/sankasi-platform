import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    environment: 'jsdom',
    globals: true,
    // BL4778: e2e/ holds Playwright specs (npm run test:e2e), not vitest suites.
    exclude: ['e2e/**', 'node_modules/**'],
  },
});