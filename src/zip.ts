import { readdir, readFile } from "node:fs/promises";
import { join, posix } from "node:path";
import { zipSync } from "fflate";
import ignore, { type Ignore } from "ignore";
import { CliError } from "./cli";

type Scope = { dir: string; matcher: Ignore };

async function loadMatcher(directory: string) {
	const [gitignore, fetanignore] = await Promise.all([
		readFile(join(directory, ".gitignore"), "utf8").catch(() => ""),
		readFile(join(directory, ".fetanignore"), "utf8").catch(() => ""),
	]);
	if (!gitignore && !fetanignore) return null;
	return ignore().add(gitignore).add(fetanignore);
}

function isIgnored(scopes: Scope[], path: string) {
	return scopes.some((scope) => {
		if (!scope.dir) return scope.matcher.ignores(path);
		const rel = posix.relative(scope.dir, path);
		if (!rel || rel.startsWith("..")) return false;
		return scope.matcher.ignores(path.endsWith("/") ? `${rel}/` : rel);
	});
}

async function walk(
	root: string,
	dir: string,
	parentScopes: Scope[],
): Promise<string[]> {
	const local = await loadMatcher(join(root, dir));
	const scopes = local
		? [...parentScopes, { dir, matcher: local }]
		: parentScopes;
	const entries = await readdir(join(root, dir), { withFileTypes: true });
	const files = await Promise.all(
		entries.map((entry) => {
			const path = posix.join(dir, entry.name);
			if (entry.isDirectory()) {
				return isIgnored(scopes, `${path}/`) ? [] : walk(root, path, scopes);
			}
			return entry.isFile() && !isIgnored(scopes, path) ? [path] : [];
		}),
	);
	return files.flat();
}

export async function listFiles(root: string) {
	const rootScope: Scope = {
		dir: "",
		matcher: ignore().add([".git/", ".fetan/"]),
	};
	const files = await walk(root, "", [rootScope]);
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
