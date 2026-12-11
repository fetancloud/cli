import { deepEqual, equal } from "node:assert/strict";
import { test } from "node:test";
import { parseRemote } from "./storage";

test("treats Windows drive paths and Unix local paths as local files", () => {
	equal(parseRemote("C:\\Users\\alice\\file.txt"), null);
	equal(parseRemote("D:/data/archive.zip"), null);
	equal(parseRemote("/tmp/file.txt"), null);
	equal(parseRemote("./file.txt"), null);
	equal(parseRemote("../file.txt"), null);
	equal(parseRemote("file.txt"), null);
});

test("parses fetan:// and bucket:key remote specs", () => {
	deepEqual(parseRemote("fetan://my-bucket/dir/file.txt"), {
		bucket: "my-bucket",
		key: "dir/file.txt",
	});
	deepEqual(parseRemote("my-bucket:dir/file.txt"), {
		bucket: "my-bucket",
		key: "dir/file.txt",
	});
});
