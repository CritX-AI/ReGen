// SPDX-License-Identifier: Apache-2.0
// Run the prepared host invocation once. Never retry.
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { resolve, isAbsolute, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { writeFile } from 'node:fs/promises';
import { need, boundFile, fileIdentity, decode, encode } from '../src/data.mjs';
import { LIMITS } from '../src/wire.mjs';
const execute = promisify(execFile);
export async function consume(root) {
  need(isAbsolute(root), 'absolute_consumer_root');
  const argv = decode(await boundFile(join(root, 'consumer-argv.json'), 131072), 131072);
  need(Array.isArray(argv) && argv.every(a => typeof a === 'string') && isAbsolute(argv[0]) && argv[1] === 'executable-build' && argv[2] === '--root' && argv[3] === root, 'prepared_consumer_arguments');
  const currentHost = await fileIdentity(argv[0]), admittedHost = await fileIdentity(join(root, 'host-package.bin'));
  need(currentHost.bytes === admittedHost.bytes && currentHost.sha256 === admittedHost.sha256, 'host_executable_changed');
  let result, exit = 0;
  try { result = await execute(argv[0], argv.slice(1), { env: {}, timeout: LIMITS.wall_ms + LIMITS.cancel_grace_ms + LIMITS.kill_grace_ms + 10000, maxBuffer: 2097152, windowsHide: true }); }
  catch (error) { result = { stdout: error.stdout ?? '', stderr: error.stderr ?? '' }; exit = typeof error.code === 'number' ? error.code : 1; }
  await writeFile(join(root, 'host-result.json'), result.stdout, { flag: 'wx' });
  await writeFile(join(root, 'host-stderr.txt'), result.stderr, { flag: 'wx' });
  await writeFile(join(root, 'host-exit.json'), encode({ exit, qualification: 'not_inferred' }), { flag: 'wx' });
  const observation = result.stdout ? decode(Buffer.from(result.stdout), 2097152) : null;
  if (exit === 0) {
    need(observation?.inventory, 'successful_host_inventory_missing');
    await writeFile(join(root, 'observation-inventory.json'), encode(observation.inventory), { flag: 'wx' });
    const plan = decode(await boundFile(join(root, 'browser-plan.json'), 131072), 131072);
    const verify = ['verify-inventory', '--root', root, '--inventory', 'observation-inventory.json', '--json'];
    for (const destination of plan.destinations) {
      need(/^[A-Za-z0-9_.-]+$/.test(destination.relative_path), 'prepared_destination');
      verify.push('--source', destination.artifact_id + '=observation-output/' + destination.relative_path);
    }
    let verification;
    try { verification = await execute(argv[0], verify, { env: {}, timeout: 30000, maxBuffer: 2097152, windowsHide: true }); }
    catch (error) { verification = { stdout: error.stdout ?? '', stderr: error.stderr ?? '' }; exit = typeof error.code === 'number' ? error.code : 1; }
    await writeFile(join(root, 'inventory-verification.json'), verification.stdout, { flag: 'wx' });
    await writeFile(join(root, 'inventory-verification-stderr.txt'), verification.stderr, { flag: 'wx' });
    await writeFile(join(root, 'inventory-verification-exit.json'), encode({ exit, scope: 'host_byte_inventory_only' }), { flag: 'wx' });
  }
  return { exit, observation };
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { need(process.argv.length === 3, 'usage_prepared_root'); const result = await consume(process.argv[2]); console.log(JSON.stringify(result)); process.exitCode = result.exit; }
  catch (error) { console.error(error.code ?? 'consumer_failed'); process.exitCode = 1; }
}
