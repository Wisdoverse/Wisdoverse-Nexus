import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { test } from "node:test";
import { publishRequired, readVersion, sdkReceipt } from "./sdk-release.mjs";

const name = "@wisdoverse/nexus-sdk";
const version = "0.1.0";
const hash = createHash("sha512").update("synthetic tarball").digest();
const integrity = `sha512-${hash.toString("base64")}`;
const predicateType = "https://slsa.dev/provenance/v1";
const record = { name, version, dist: { integrity, attestations: { provenance: { predicateType } } } };
const reply = (data, status = 200) => async () => Response.json(data, { status });

test("only a missing package or exact version permits publication", async () => {
  const missingPackage = await readVersion(name, version, reply({ error: "Not found" }, 404));
  const missingVersion = await readVersion(name, version, reply({ name, versions: {} }));
  assert.equal(publishRequired(missingPackage, integrity), true);
  assert.equal(publishRequired(missingVersion, integrity), true);
  assert.deepEqual(await readVersion(name, version, reply({ name, versions: { [version]: record } })), record);
});

test("registry lookup matches the requested version across version maps", async () => {
  for (let count = 1; count <= 8; count += 1) {
    const target = `1.${count}.0`;
    const expected = { name, version: target, description: "requested version" };
    const decoys = Array.from({ length: count }, (_, index) => {
      const other = `1.${count}.${count - index}`;
      return [other, { name, version: other }];
    });
    const packument = (entries) => ({
      name, versions: Object.fromEntries(entries), "dist-tags": { latest: decoys[0][0] },
    });

    assert.equal(await readVersion(name, target, reply(packument(decoys))), null, `${target} absent`);
    for (let position = 0; position <= count; position += 1) {
      const entries = decoys.toSpliced(position, 0, [target, expected]);
      assert.deepEqual(await readVersion(name, target, reply(packument(entries))), expected,
        `${target} at index ${position}`);
    }
  }
});

test("registry lookup rejects invalid responses and transient errors", async () => {
  const target = { name, version };
  const valid = { name, versions: { [version]: target } };
  for (const status of [403, 404, 429, 500, 502, 503, 504]) {
    const body = status === 404 ? { error: "Proxy route missing" } : { ...valid, error: "Not found" };
    await assert.rejects(readVersion(name, version, reply(body, status)), /Could not read/);
  }
  for (const versions of [undefined, null, [], "invalid", { [version]: { name } }]) {
    await assert.rejects(readVersion(name, version, reply({ name, versions })), assert.AssertionError);
  }
  for (const invalid of [
    { ...valid, name: "other-package" },
    { name, versions: { [version]: { ...target, name: "other-package" } } },
    { name, versions: { [version]: { ...target, version: "0.1.1" } } },
  ]) {
    await assert.rejects(readVersion(name, version, reply(invalid)), assert.AssertionError);
  }
  await assert.rejects(readVersion(name, version, async () => new Response("{")), SyntaxError);
  await assert.rejects(readVersion(name, version, async () => { throw new Error("network unavailable"); }), /network/);
});

test("an existing version requires matching integrity and its own provenance", () => {
  assert.equal(publishRequired(record, integrity), false);
  assert.throws(() => publishRequired(record, "different"), /integrity differs/);
  assert.throws(() => publishRequired({ ...record, dist: { integrity } }, integrity), /provenance is missing/);
});

test("the verified SDK receipt preserves the original workflow and commit", () => {
  const repository = "https://github.com/Wisdoverse/Wisdoverse-Nexus";
  const workflow = ".github/workflows/release.yml";
  const ref = "refs/tags/v0.1.0";
  const sourceSha = "a".repeat(40);
  const statement = {
    predicateType,
    subject: [{ name: `pkg:npm/%40wisdoverse/nexus-sdk@${version}`, digest: { sha512: hash.toString("hex") } }],
    predicate: { buildDefinition: {
      externalParameters: { workflow: { repository, path: workflow, ref } },
      resolvedDependencies: [{ uri: `git+${repository}@${ref}`, digest: { gitCommit: sourceSha } }],
    } },
  };
  const encoded = (value) => ({
    predicateType, bundle: { dsseEnvelope: { payload: Buffer.from(JSON.stringify(value)).toString("base64") } },
  });
  const audit = (entry) => ({ invalid: [], missing: [], verified: [entry] });
  const verified = { name, version, attestationBundles: [encoded(statement)] };
  assert.deepEqual(sdkReceipt(record, integrity, audit(verified)), {
    spec: `${name}@${version}`, integrity, repository, workflow, sourceSha,
  });
  assert.throws(() => sdkReceipt(record, integrity, audit({ ...verified, name: "other-package" })), /did not verify/);
  assert.throws(() => sdkReceipt(record, integrity, audit({ ...verified, attestationBundles: [] })), /did not verify/);
  const wrongSubject = { ...statement, subject: [{ ...statement.subject[0], digest: { sha512: "0".repeat(128) } }] };
  assert.throws(() => sdkReceipt(record, integrity, audit({ ...verified, attestationBundles: [encoded(wrongSubject)] })));
});
