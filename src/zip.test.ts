import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { listFiles } from "./zip";

async function scratch() {
	const root = await mkdtemp(join(tmpdir(), "fetan-cli-"));
	await Promise.all([
		mkdir(join(root, "src"), { recursive: true }),
		mkdir(join(root, "dist"), { recursive: true }),
		mkdir(join(root, "node_modules", "dep"), { recursive: true }),
		mkdir(join(root, ".git"), { recursive: true }),
		mkdir(join(root, ".fetan"), { recursive: true }),
	]);
	await Promise.all([
		writeFile(join(root, "src", "index.ts"), "export {};\n"),
		writeFile(join(root, "README.md"), "# app\n"),
		writeFile(join(root, "dist", "bundle.js"), "x\n"),
		writeFile(join(root, "debug.log"), "log\n"),
		writeFile(join(root, "node_modules", "dep", "index.js"), "x\n"),
		writeFile(join(root, ".git", "config"), "x\n"),
		writeFile(join(root, ".fetan", "project.json"), "{}\n"),
	]);
	return root;
}

test("keeps files that .gitignore allows and always skips .git and .fetan", async () => {
	const root = await scratch();
	await writeFile(join(root, ".gitignore"), "dist/\n*.log\nnode_modules/\n");
	try {
		assert.deepEqual(await listFiles(root), [
			".gitignore",
			"README.md",
			"src/index.ts",
		]);
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});

test("without a .gitignore only .git and .fetan are skipped", async () => {
	const root = await mkdtemp(join(tmpdir(), "fetan-cli-"));
	await mkdir(join(root, ".git"), { recursive: true });
	await mkdir(join(root, ".fetan"), { recursive: true });
	await Promise.all([
		writeFile(join(root, "app.ts"), "export {};\n"),
		writeFile(join(root, ".git", "config"), "x\n"),
		writeFile(join(root, ".fetan", "project.json"), "{}\n"),
	]);
	try {
		assert.deepEqual(await listFiles(root), ["app.ts"]);
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});

test("applies .fetanignore and nested .gitignore rules", async () => {
	const root = await scratch();
	await writeFile(join(root, ".gitignore"), "node_modules/\n");
	await writeFile(join(root, ".fetanignore"), "README.md\n");
	await writeFile(join(root, "src", ".gitignore"), "*.secret\n");
	await writeFile(join(root, "src", "keys.secret"), "secret\n");
	try {
		assert.deepEqual(await listFiles(root), [
			".fetanignore",
			".gitignore",
			"debug.log",
			"dist/bundle.js",
			"src/.gitignore",
			"src/index.ts",
		]);
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});
