import { readdir, readFile } from "node:fs/promises";
import { join, posix } from "node:path";
import { zipSync } from "fflate";
import ignore, { type Ignore } from "ignore";
import { CliError } from "./cli";

async function walk(root: string, dir: string, matcher: Ignore) {
	const entries = await readdir(join(root, dir), { withFileTypes: true });
	const files: string[][] = await Promise.all(
		entries.map((entry) => {
			const path = posix.join(dir, entry.name);
			if (entry.isDirectory()) {
				return matcher.ignores(`${path}/`) ? [] : walk(root, path, matcher);
			}
			return entry.isFile() && !matcher.ignores(path) ? [path] : [];
		}),
	);
	return files.flat();
}

export async function listFiles(root: string) {
	const gitignore = await readFile(join(root, ".gitignore"), "utf8").catch(
		() => "",
	);
	const files = await walk(
		root,
		"",
		ignore().add([".git/", ".fetan/"]).add(gitignore),
	);
	return files.sort();
}

export async function createArchive(root: string) {
	const files = await listFiles(root);
	if (files.length === 0) throw new CliError("There are no files to deploy.");
	return zipSync(
		Object.fromEntries(
			await Promise.all(
				files.map(async (file) => [file, await readFile(join(root, file))]),
			),
		),
	);
}
