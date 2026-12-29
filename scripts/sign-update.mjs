import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const [version, installer, keyFile] = process.argv.slice(2);
if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error('Expected major.minor.patch');
const key = createPrivateKey({ key: readFileSync(keyFile), type: 'pkcs8', format: 'der' });
const pub = createPublicKey(key);
const raw = pub.export({type: 'spki', format: 'der'}).subarray(-32);
if (!raw.equals(readFileSync('update-public.bin'))) throw Error('Signing key mismatch');
const hash = createHash('sha256').update(readFileSync(installer)).digest('hex');
const message = Buffer.from(version + '\n' + hash);
const signature = sign(null, message, key);
if (!verify(null, message, pub, signature)) throw Error('Invalid signature');
writeFileSync(join(dirname(installer), 'doen444-update.bin'), Buffer.concat([signature, message]));
