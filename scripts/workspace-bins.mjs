import { execFileSync } from "node:child_process";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const command = process.argv[2];
const metadata = JSON.parse(
	execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
		cwd: root,
		encoding: "utf8",
	}),
);
const bins = metadata.packages.flatMap((pkg) =>
	pkg.targets
		.filter((target) => target.kind.includes("bin"))
		.map((target) => ({ name: target.name, directory: dirname(pkg.manifest_path) })),
);

if (command === "names") {
	for (const bin of bins) {
		console.log(bin.name);
	}
} else if (command === "install") {
	for (const bin of bins) {
		execFileSync("cargo", ["install", "--path", bin.directory, "--force"], {
			cwd: root,
			stdio: "inherit",
		});
	}
} else {
	console.error("usage: node scripts/workspace-bins.mjs <names|install>");
	process.exit(1);
}
