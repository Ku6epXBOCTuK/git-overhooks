import { readFileSync, writeFileSync } from "node:fs";

const version = process.argv[2];

if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
	console.error("usage: node scripts/bump-version.mjs <version>");
	process.exit(1);
}

function replace(path, pattern, label) {
	const file = new URL(path, import.meta.url);
	const content = readFileSync(file, "utf8");
	const updated = content.replace(pattern, `$1${version}$2`);

	if (updated === content) {
		throw new Error(`no ${label} to update in ${path}`);
	}

	writeFileSync(file, updated);
	console.log(`${path} -> ${version}`);
}

replace("../package.json", /^([ \t]*"version": ")[^"]+(",?\r?)$/m, "package version");
replace("../Cargo.toml", /^(version = ")[^"]+("\r?)$/m, "workspace version");

for (const name of ["git-overhooks", "goh-core", "goh-comments", "goh-ascii"]) {
	replace(
		"../Cargo.lock",
		new RegExp(`(name = "${name}"\\r?\\nversion = ")[^"]+(")`),
		`lockfile version for ${name}`,
	);
}
