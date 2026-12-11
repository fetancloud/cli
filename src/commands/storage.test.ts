import assert from "node:assert/strict";
import test from "node:test";
import { parseRemote } from "./storage";

test("treats Windows drive paths and Unix local paths as local files", () => {
	assert.equal(parseRemote("C:\\Users\\alice\\file.txt"), null);
	assert.equal(parseRemote("D:/data/archive.zip"), null);
	assert.equal(parseRemote("/tmp/file.txt"), null);
	assert.equal(parseRemote("./file.txt"), null);
	assert.equal(parseRemote("../file.txt"), null);
	assert.equal(parseRemote("file.txt"), null);
});

test("parses fetan:// and bucket:key remote specs", () => {
	assert.deepEqual(parseRemote("fetan://my-bucket/dir/file.txt"), {
		bucket: "my-bucket",
		key: "dir/file.txt",
	});
	assert.deepEqual(parseRemote("my-bucket:dir/file.txt"), {
		bucket: "my-bucket",
		key: "dir/file.txt",
	});
});
