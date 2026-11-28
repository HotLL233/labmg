import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: './tests/ui',
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: 'list',
  use: {
    baseURL: process.env.LABOS_UI_BASE_URL || 'http://127.0.0.1:5173',
    channel: process.env.LABOS_BROWSER_CHANNEL || 'msedge',
    viewport: { width: 1440, height: 960 },
    actionTimeout: 8000,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure'
  }
})
