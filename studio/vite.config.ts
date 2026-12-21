import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "node:path";

// Tauri expects a fixed port; fail if it is taken.
export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: { "@": path.resolve(__dirname, "src") },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // The Rust shell writes into src-tauri/target; watching it makes Vite
    // crash with EBUSY on Windows.
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
