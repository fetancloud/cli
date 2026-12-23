export type ZoneRecord = {
	type: string;
	name: string;
	content: string;
	ttl: number;
	priority?: number;
};

type ParsedZone = {
	records: ZoneRecord[];
	skipped: { line: number; text: string; reason: string }[];
};

function isIPv4(value: string) {
	const parts = value.split(".");
	return (
		parts.length === 4 &&
		parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) <= 255)
	);
}

function isIPv6(value: string) {
	if (!value.includes(":") || !/^[0-9a-f:.]+$/i.test(value)) return false;
	const doubles = value.split("::").length - 1;
	if (doubles > 1) return false;
	const groups = value.split(":").filter(Boolean);
	return doubles === 1 ? groups.length < 8 : groups.length === 8;
}

function tokenize(line: string) {
	const tokens: string[] = [];
	let current = "";
	let quoted = false;
	for (let i = 0; i < line.length; i++) {
		const char = line[i] ?? "";
		if (char === "\\" && quoted && i + 1 < line.length) {
			current += line[++i];
			continue;
		}
		if (char === '"') {
			if (quoted) {
				tokens.push(`"${current}`);
				current = "";
			}
			quoted = !quoted;
			continue;
		}
		if (!quoted && char === ";") break;
		if (!quoted && /\s/.test(char)) {
			if (current) tokens.push(current);
			current = "";
			continue;
		}
		current += char;
	}
	if (current) tokens.push(current);
	return tokens;
}

function relative(name: string, zone: string) {
	const clean = name.replace(/\.$/, "");
	if (clean === "@" || clean === zone) return "@";
	if (clean.endsWith(`.${zone}`)) return clean.slice(0, -(zone.length + 1));
	return clean;
}

function host(value: string) {
	return value.replace(/\.$/, "");
}

export function parseZoneFile(text: string, zone: string): ParsedZone {
	const records: ParsedZone["records"] = [];
	const skipped: ParsedZone["skipped"] = [];
	let lastName = "@";
	let defaultTtl = 3600;

	const parseLine = (raw: string, index: number) => {
		const line = raw.replace(/\r$/, "");
		if (!line.trim() || line.trim().startsWith(";")) return;
		const tokens = tokenize(line);
		if (tokens.length === 0) return;
		const [head] = tokens;
		if (!head) return;
		if (head === "$TTL") {
			defaultTtl = Number(tokens[1]) || defaultTtl;
			return;
		}
		if (head.startsWith("$")) return;

		const startsWithSpace = /^\s/.test(line);
		let name = lastName;
		let i = 0;
		if (!startsWithSpace) {
			name = relative(head, zone);
			i = 1;
		}
		lastName = name;
		let ttl = defaultTtl;
		while (i < tokens.length) {
			const token = (tokens[i] ?? "").toUpperCase();
			if (/^\d+$/.test(token)) ttl = Number(token);
			else if (token !== "IN") break;
			i++;
		}
		const type = tokens[i]?.toUpperCase();
		const data = tokens.slice(i + 1);
		const fail = (reason: string) => {
			skipped.push({ line: index + 1, text: line.trim(), reason });
		};

		// the zone's SOA and apex nameservers are ours, not the import's.
		if (type === "SOA" || (type === "NS" && name === "@")) return;
		const base = { name, ttl };
		switch (type) {
			case "A":
				if (!isIPv4(data[0] ?? "")) return fail("Invalid IPv4 address");
				records.push({ ...base, type, content: data[0] ?? "" });
				return;
			case "AAAA":
				if (!isIPv6(data[0] ?? "")) return fail("Invalid IPv6 address");
				records.push({ ...base, type, content: data[0] ?? "" });
				return;
			case "CNAME":
			case "NS":
				if (!data[0]) return fail("Missing target");
				records.push({ ...base, type, content: host(data[0]) });
				return;
			case "MX":
				if (data.length < 2) return fail("Expected priority and mail server");
				records.push({
					...base,
					type,
					priority: Number(data[0]),
					content: host(data[1] ?? ""),
				});
				return;
			case "TXT":
				if (data.length === 0) return fail("Missing text");
				records.push({
					...base,
					type,
					content: data.map((d) => d.replace(/^"/, "")).join(""),
				});
				return;
			default:
				fail(type ? `${type} records are not supported` : "Unreadable line");
		}
	};
	for (const [index, raw] of text.split("\n").entries()) parseLine(raw, index);

	return { records, skipped };
}
