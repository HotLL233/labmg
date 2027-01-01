import { defineConfig, loadEnv } from 'vite'
import { fileURLToPath, URL } from 'node:url'
import pkg from './package.json'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'
import AutoImport from 'unplugin-auto-import/vite'
import Components from 'unplugin-vue-components/vite'
import { ElementPlusResolver } from 'unplugin-vue-components/resolvers'

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, fileURLToPath(new URL('.', import.meta.url)), '')
  const proxy = {
    '/api': { target: env.LABOS_API_PROXY_URL || 'http://127.0.0.1:18180', changeOrigin: true, rewrite: (path: string) => path.replace(/^\/api(?=\/(?:login|getInfo|logout|captchaImage)(?:\?|$))/, '') },
    '/wz/prod-api': { target: env.LABOS_API_PROXY_URL || 'http://127.0.0.1:18180', changeOrigin: true, rewrite: (path: string) => path.replace(/^\/wz\/prod-api(?=\/(?:login|getInfo|logout|captchaImage)(?:\?|$))/, '').replace(/^\/wz\/prod-api/, '/api') }
  }
  return {
    base: './',
    define: {
      __APP_VERSION__: JSON.stringify(pkg.version),
      'import.meta.env.VITE_ACCESS_MODE': JSON.stringify('frontend'),
      'import.meta.env.VITE_API_URL': JSON.stringify('/'),
      'import.meta.env.VITE_WITH_CREDENTIALS': JSON.stringify('true'),
      'import.meta.env.VITE_LABOS_LEGACY_URL': JSON.stringify(
        env.VITE_LABOS_LEGACY_URL || '/'
      )
    },
    resolve: {
      alias: Object.fromEntries(
        Object.entries({
          '@': './src', '@views': './src/views', '@imgs': './src/assets/images',
          '@icons': './src/assets/icons', '@utils': './src/utils',
          '@stores': './src/store', '@styles': './src/assets/styles'
        }).map(([key, value]) => [key, fileURLToPath(new URL(value, import.meta.url))])
      )
    },
    server: { host: '127.0.0.1', port: 3006, strictPort: true, open: false, proxy },
    preview: { host: '127.0.0.1', port: 3006, strictPort: true, proxy },
    build: { outDir: 'dist', emptyOutDir: true },
    plugins: [
      vue(),
      tailwindcss(),
      AutoImport({
        imports: ['vue', 'vue-router', 'pinia', '@vueuse/core'],
        dts: 'src/types/import/auto-imports.d.ts',
        resolvers: [ElementPlusResolver()]
      }),
      Components({
        dts: 'src/types/import/components.d.ts',
        resolvers: [ElementPlusResolver()]
      })
    ],
    css: {
      preprocessorOptions: {
        scss: {
          additionalData: '@use "@styles/core/el-light.scss" as *; @use "@styles/core/mixin.scss" as *;'
        }
      }
    }
  }
})
