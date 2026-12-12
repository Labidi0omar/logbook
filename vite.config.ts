import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1430, // Must match devUrl in src-tauri/tauri.conf.json.
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
