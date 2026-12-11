import { defineConfig } from "tsdown";

export default defineConfig({
	entry: { index: "./src/index.ts" },
	format: "esm",
	outDir: "./dist",
	clean: true,
	banner: { js: "#!/usr/bin/env node" },
	// Runtime dependencies are declared in package.json, so npm installs them.
	deps: { neverBundle: true },
});
