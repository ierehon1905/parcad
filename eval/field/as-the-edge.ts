#!/usr/bin/env bun
// The server under test, as a client behind an edge sees it.
//
//     bun eval/field/as-the-edge.ts LISTEN_PORT UPSTREAM_PORT ACCOUNT KEY_DIR
//
// Forwards everything to `parcad serve --hosted --edge-key KEY_DIR/edge.pub
// --public-host http://127.0.0.1:LISTEN_PORT --edge-origin
// http://127.0.0.1:UPSTREAM_PORT` on UPSTREAM_PORT, signing a pass for ACCOUNT
// on each request the way the edge does (crates/parcad-host/src/edge.rs). What
// only a server behind an edge lists — send_feedback — is then on the surface.
// The key pair is made on the first run; README.md, "Behind an edge", says why.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [listen, upstream, account, keyDir] = process.argv.slice(2);
if (!listen || !upstream || !account || !keyDir) {
  console.error("usage: bun eval/field/as-the-edge.ts LISTEN_PORT UPSTREAM_PORT ACCOUNT KEY_DIR");
  process.exit(2);
}

const issuer = `http://127.0.0.1:${listen}`;
const origin = `http://127.0.0.1:${upstream}`;
const b64 = (bytes: ArrayBuffer | Uint8Array) => Buffer.from(bytes as ArrayBuffer).toString("base64url");

async function keyPair(): Promise<CryptoKey> {
  mkdirSync(keyDir, { recursive: true });
  const secret = join(keyDir, "edge.jwk");
  if (!existsSync(secret)) {
    const pair = (await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"])) as CryptoKeyPair;
    writeFileSync(secret, JSON.stringify(await crypto.subtle.exportKey("jwk", pair.privateKey)));
    writeFileSync(join(keyDir, "edge.pub"), b64(await crypto.subtle.exportKey("raw", pair.publicKey)) + "\n");
  }
  return crypto.subtle.importKey("jwk", JSON.parse(readFileSync(secret, "utf8")), "Ed25519", false, ["sign"]);
}

const key = await keyPair();

async function pass(): Promise<string> {
  const now = Math.floor(Date.now() / 1000);
  const header = b64(new TextEncoder().encode(JSON.stringify({ alg: "EdDSA", typ: "parcad-edge+jwt" })));
  const claims = b64(new TextEncoder().encode(JSON.stringify({ iss: issuer, aud: origin, sub: account, iat: now, exp: now + 60 })));
  const signature = await crypto.subtle.sign("Ed25519", key, new TextEncoder().encode(`${header}.${claims}`));
  return `${header}.${claims}.${b64(signature)}`;
}

Bun.serve({
  port: Number(listen),
  hostname: "127.0.0.1",
  idleTimeout: 255,
  async fetch(request) {
    const url = new URL(request.url);
    const headers = new Headers(request.headers);
    headers.set("authorization", `Bearer ${await pass()}`);
    headers.set("host", `127.0.0.1:${upstream}`);
    // fetch hands back a body it has already decompressed, so ask for none and claim none.
    headers.delete("accept-encoding");
    const body = request.method === "GET" || request.method === "HEAD" ? undefined : await request.arrayBuffer();
    const answer = await fetch(`${origin}${url.pathname}${url.search}`, { method: request.method, headers, body, redirect: "manual" });
    const out = new Headers(answer.headers);
    out.delete("content-encoding");
    out.delete("content-length");
    if (process.env.EDGE_LOG) {
      const sent = body ? new TextDecoder().decode(body).slice(0, 300) : "";
      const text = await answer.text();
      console.error(`${request.method} ${url.pathname} -> ${answer.status} ${answer.headers.get("content-type")}\n  sent ${sent}\n  got  ${text.slice(0, 400)}`);
      return new Response(text, { status: answer.status, statusText: answer.statusText, headers: out });
    }
    return new Response(answer.body, { status: answer.status, statusText: answer.statusText, headers: out });
  },
});
console.error(`as the edge: ${issuer} -> ${origin}, every request signed for ${account}`);
