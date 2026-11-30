import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;
// Tauri `devUrl` 1420 bekler (tauri dev PORT vermez). Mock/önizleme sunucusu PORT env ile başka porta alınabilir,
// böylece gerçek uygulama açıkken arayüz tek başına da çalıştırılabilir.
// @ts-expect-error process is a nodejs global
const port = Number(process.env.PORT) || 1420;

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [react(), tailwindcss()],

  // Tauri geliştirme/derleme için Vite ayarları
  //
  // 1. Rust hatalarını gizlememesi için ekranı temizleme
  clearScreen: false,
  // 2. Tauri sabit port bekler; port doluysa hata ver
  server: {
    port,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. `src-tauri` izlenmez
      ignored: ["**/src-tauri/**"],
    },
  },
}));
