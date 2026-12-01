import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const registry = "https://registry.npmjs.org";
const repository = "https://github.com/Wisdoverse/Wisdoverse-Nexus";
const workflowPath = ".github/workflows/release.yml";
const predicateType = "https://slsa.dev/provenance/v1";
const sdk = fileURLToPath(new URL("../sdk/typescript/", import.meta.url));
const readJson = (file) => JSON.parse(readFileSync(file, "utf8"));
const manifest = readJson(join(sdk, "package.json"));
const spec = `${manifest.name}@${manifest.version}`;

function npm(args, cwd) {
  return execFileSync("npm", args, {
    cwd, encoding: "utf8", maxBuffer: 8 * 1024 * 1024, stdio: ["ignore", "pipe", "inherit"],
  });
}

export async function readVersion(name, version, request = fetch) {
  const response = await request(`${registry}/${encodeURIComponent(name)}`, {
    headers: { accept: "application/json", "cache-control": "no-cache" },
    redirect: "error", signal: AbortSignal.timeout(15_000),
  });
  if (response.status === 404 && (await response.json()).error === "Not found") return null;
  assert(response.ok, `Could not read ${name} from npm (HTTP ${response.status})`);
  const packument = await response.json();
  assert.equal(packument.name, name);
  assert(packument.versions && typeof packument.versions === "object" && !Array.isArray(packument.versions));
  if (!Object.hasOwn(packument.versions, version)) return null;
  const record = packument.versions[version];
  assert.equal(record.name, name);
  assert.equal(record.version, version);
  return record;
}

export function publishRequired(record, integrity) {
  if (record === null) return true;
  assert.equal(record.dist?.integrity, integrity, "Published SDK integrity differs from the packed tarball");
  assert.equal(record.dist?.attestations?.provenance?.predicateType, predicateType, "SDK provenance is missing");
  return false;
}

export function sdkReceipt(record, integrity, audit) {
  assert.equal(publishRequired(record, integrity), false, "The exact SDK version is missing");
  assert.deepEqual(audit.invalid, []);
  assert.deepEqual(audit.missing, []);
  const verified = audit.verified.find(({ name, version }) => name === record.name && version === record.version);
  const attestations = verified?.attestationBundles?.filter((item) => item.predicateType === predicateType);
  assert.equal(attestations?.length, 1, "npm did not verify provenance for this SDK version");
  const statement = JSON.parse(Buffer.from(attestations[0].bundle.dsseEnvelope.payload, "base64").toString("utf8"));
  assert.equal(statement.predicateType, predicateType);
  const subject = `pkg:npm/${record.name.replace(/^@/, "%40")}@${record.version}`;
  const sha512 = Buffer.from(integrity.slice("sha512-".length), "base64").toString("hex");
  assert(statement.subject.some(({ name, digest }) => name === subject && digest.sha512 === sha512));
  const build = statement.predicate.buildDefinition;
  const workflow = build.externalParameters.workflow;
  assert.equal(workflow.repository, repository);
  assert.equal(workflow.path, workflowPath);
  assert.match(workflow.ref, /^refs\/tags\/v[\w.+-]+$/);
  const source = build.resolvedDependencies.find(({ uri }) => uri === `git+${repository}@${workflow.ref}`);
  const sourceSha = source?.digest.gitCommit;
  assert.match(sourceSha ?? "", /^[0-9a-f]{40}$/);
  return { spec: `${record.name}@${record.version}`, integrity, repository, workflow: workflowPath, sourceSha };
}

function pack(directory) {
  directory = resolve(directory);
  mkdirSync(directory, { recursive: true });
  const result = JSON.parse(npm(["pack", "--json", "--ignore-scripts", "--pack-destination", directory], sdk));
  assert.equal(result.length, 1);
  const [{ name, version, filename, integrity }] = result;
  assert.equal(`${name}@${version}`, spec);
  assert.equal(basename(filename), filename);
  const tarball = join(directory, filename);
  assert.equal(integrity, `sha512-${createHash("sha512").update(readFileSync(tarball)).digest("base64")}`);
  return { spec, integrity, tarball };
}

function withConsumer(input, check) {
  const cwd = mkdtempSync(join(tmpdir(), "nexus-sdk-consumer-"));
  try {
    writeFileSync(join(cwd, "package.json"), '{"private":true}\n');
    const userconfig = join(cwd, "npmrc");
    writeFileSync(userconfig, "");
    const run = (...args) => npm([
      "--registry", registry, "--userconfig", userconfig, "--cache", join(cwd, "cache"), "--prefer-online", ...args,
    ], cwd);
    run("install", "--ignore-scripts", "--no-audit", "--no-fund", "--save-exact", "--package-lock", input);
    const packagePath = `node_modules/${manifest.name}`;
    const installed = readJson(join(cwd, packagePath, "package.json"));
    assert.equal(`${installed.name}@${installed.version}`, spec);
    return check(run, cwd, readJson(join(cwd, "package-lock.json")).packages[packagePath]);
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}

function checkExports(cwd) {
  const source = join(cwd, "consumer.ts");
  writeFileSync(source, `
import { NexisClient, WebSocketManager, type Room } from "${manifest.name}";
const room: Room = { id: "synthetic-room", name: "Synthetic" };
// @ts-expect-error The public Room identifier is a string.
const invalid: Room = { id: 1, name: "Synthetic" };
void [NexisClient, WebSocketManager, room, invalid];
`);
  execFileSync(process.execPath, [
    "-e", `const sdk = require(${JSON.stringify(manifest.name)});
for (const name of ["NexisClient", "WebSocketManager"]) {
  if (typeof sdk[name] !== "function") throw new Error("Missing SDK export: " + name);
}`,
  ], { cwd, stdio: "inherit" });
  execFileSync(process.execPath, [
    join(sdk, "node_modules/typescript/bin/tsc"), "--noEmit", "--strict", "--target", "es2020",
    "--module", "node16", source,
  ], { cwd, stdio: "inherit" });
}

function verifyPublished(record, integrity) {
  assert.equal(publishRequired(record, integrity), false, "Published SDK version is missing");
  return withConsumer(spec, (run, cwd, locked) => {
    assert.equal(locked.integrity, integrity, "Consumer lockfile integrity differs");
    checkExports(cwd);
    const audit = JSON.parse(run("audit", "signatures", "--json", "--include-attestations"));
    return sdkReceipt(record, integrity, audit);
  });
}

function output(fields) {
  console.log(JSON.stringify(fields));
  if (process.env.GITHUB_OUTPUT) {
    for (const [key, value] of Object.entries(fields)) {
      assert(!/[\r\n]/.test(String(value)));
      appendFileSync(process.env.GITHUB_OUTPUT, `${key}=${value}\n`);
    }
  }
}

async function main(mode, argument, expectedIntegrity) {
  if (mode === "local") {
    const directory = mkdtempSync(join(tmpdir(), "nexus-sdk-pack-"));
    try {
      const { tarball, integrity } = argument ? { tarball: resolve(argument) } : pack(directory);
      withConsumer(tarball, (_run, cwd, locked) => {
        if (integrity) assert.equal(locked.integrity, integrity);
        checkExports(cwd);
      });
      console.log(`Fresh SDK consumer passed for ${spec}`);
    } finally {
      rmSync(directory, { recursive: true, force: true });
    }
  } else if (mode === "prepare") {
    const packed = pack(argument);
    const record = await readVersion(manifest.name, manifest.version);
    output({ ...packed, publish: publishRequired(record, packed.integrity) });
  } else if (mode === "verify") {
    assert.equal(argument, spec, "Expected the SDK manifest name and exact version");
    assert.match(expectedIntegrity ?? "", /^sha512-[A-Za-z0-9+/]{86}==$/);
    const record = await readVersion(manifest.name, manifest.version);
    const receipt = verifyPublished(record, expectedIntegrity);
    if (process.env.EXPECTED_SDK_SOURCE_SHA) assert.equal(receipt.sourceSha, process.env.EXPECTED_SDK_SOURCE_SHA);
    output({ receipt: JSON.stringify(receipt) });
  } else {
    throw new Error("Use sdk-release.mjs local [tarball], prepare <directory>, or verify <spec> <integrity>");
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main(...process.argv.slice(2));
}
