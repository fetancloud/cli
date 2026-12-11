import { deepEqual, equal } from "node:assert/strict";
import { test } from "node:test";
import { formatDotenvValue, parseDotenv } from "./env";

test("parses dotenv files with comments, export prefix, and quotes", () => {
	const input = [
		"# database config",
		"PORT=3000",
		"export NODE_ENV=production",
		'GREETING="hello\\nworld"',
		"SINGLE='literal $VALUE'",
		"INLINE=abc # trailing comment",
	].join("\n");
	deepEqual(parseDotenv(input), [
		{ key: "PORT", value: "3000" },
		{ key: "NODE_ENV", value: "production" },
		{ key: "GREETING", value: "hello\nworld" },
		{ key: "SINGLE", value: "literal $VALUE" },
		{ key: "INLINE", value: "abc" },
	]);
});

test("formats dotenv values safely", () => {
	equal(formatDotenvValue("simple"), "simple");
	equal(formatDotenvValue(""), '""');
	equal(formatDotenvValue("a b\nc"), '"a b\\nc"');
});
