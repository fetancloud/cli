import assert from "node:assert/strict";
import { test } from "node:test";
import { parseZoneFile } from "#/zone";

test("reads a BIND zone into records relative to the zone", () => {
	const { records, skipped } = parseZoneFile(
		[
			"$ORIGIN example.com.",
			"$TTL 300",
			"@ IN SOA ns1.example.com. admin.example.com. 1 2 3 4 5",
			"@ IN NS ns1.example.com.",
			"@ 3600 IN A 203.0.113.20",
			"www IN CNAME example.com.",
			"@ IN MX 10 mail.example.com.",
			'@ IN TXT "v=spf1 mx " "-all" ; mail',
			"_sip IN SRV 1 2 5060 sip.example.com.",
		].join("\n"),
		"example.com",
	);
	assert.deepEqual(records, [
		{ name: "@", ttl: 3600, type: "A", content: "203.0.113.20" },
		{ name: "www", ttl: 300, type: "CNAME", content: "example.com" },
		{
			name: "@",
			ttl: 300,
			type: "MX",
			priority: 10,
			content: "mail.example.com",
		},
		{ name: "@", ttl: 300, type: "TXT", content: "v=spf1 mx -all" },
	]);
	assert.deepEqual(
		skipped.map((line) => line.reason),
		["SRV records are not supported"],
	);
});
