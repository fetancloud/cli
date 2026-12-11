import assert from "node:assert/strict";
import test from "node:test";
import {
	compareSemver,
	isStandaloneBinary,
	parseChecksum,
	resolveAssetName,
} from "./upgrade";

test("compares semantic versions with or without v prefix", () => {
	assert.equal(compareSemver("0.2.0", "0.1.0"), 1);
	assert.equal(compareSemver("v1.0.0", "0.9.9"), 1);
	assert.equal(compareSemver("0.1.0", "v0.1.0"), 0);
	assert.equal(compareSemver("0.1.0", "0.1.1"), -1);
});

test("detects whether executable is node/bun or standalone fetan binary", () => {
	assert.equal(isStandaloneBinary("/usr/bin/node"), false);
	assert.equal(
		isStandaloneBinary("C:\\Program Files\\nodejs\\node.exe"),
		false,
	);
	assert.equal(isStandaloneBinary("/usr/bin/bun"), false);
	assert.equal(isStandaloneBinary("/home/user/.fetan/bin/fetan"), true);
	assert.equal(isStandaloneBinary("C:\\Users\\alice\\.fetan\\fetan.exe"), true);
});

test("resolves release asset names for supported targets", () => {
	assert.equal(
		resolveAssetName("darwin", "arm64", false),
		"fetan-darwin-arm64.tar.gz",
	);
	assert.equal(
		resolveAssetName("linux", "x64", false),
		"fetan-linux-x64.tar.gz",
	);
	assert.equal(
		resolveAssetName("linux", "arm64", true),
		"fetan-linux-arm64-musl.tar.gz",
	);
	assert.equal(
		resolveAssetName("win32", "x64", false),
		"fetan-windows-x64.zip",
	);
});

test("parses matching SHA256 checksum from SHA256SUMS.txt", () => {
	const sums = [
		"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  fetan-darwin-arm64.tar.gz",
		"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *release/fetan-linux-x64.tar.gz",
	].join("\n");
	assert.equal(
		parseChecksum(sums, "fetan-linux-x64.tar.gz"),
		"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
	);
	assert.equal(parseChecksum(sums, "fetan-windows-x64.zip"), null);
});
