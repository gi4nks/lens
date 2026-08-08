import { defineConfig } from 'tsup';

export default defineConfig({
  entry: ['src/cli.ts'],
  format: ['esm'],
  target: 'node20',
  clean: true,
  bundle: true,
  minify: false,
  sourcemap: true,
  external: ['@lydell/node-pty', 'better-sqlite3', '@vercel/oidc'],
  noExternal: ['ai', '@gi4nks/wise', '@gi4nks/ink', '@ai-sdk/anthropic', '@ai-sdk/google', '@ai-sdk/openai', '@ai-sdk/openai-compatible']
});
