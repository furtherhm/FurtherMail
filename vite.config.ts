import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { readFileSync, readdirSync } from "node:fs";

// Package PDF resources with the app so opening a document never needs a CDN.
export default defineConfig({
  plugins: [
    vue(),
    {
      name: "local-pdf-resources",
      generateBundle() {
        for (const dir of ["cmaps", "standard_fonts", "wasm"]) {
          const base = "node_modules/pdfjs-dist/" + dir;
          for (const name of readdirSync(base)) {
            if (name.startsWith("quickjs") || name.endsWith(".wasm")) continue;
            this.emitFile({
              type: "asset",
              fileName: "pdf/" + dir + "/" + name,
              source: readFileSync(base + "/" + name),
            });
          }
        }
        this.emitFile({
          type: "asset",
          fileName: "pdf/LICENSE",
          source: readFileSync("node_modules/pdfjs-dist/LICENSE"),
        });
      },
    },
  ],
});
