import { createHash, createHmac } from "node:crypto";
import { createServer, type IncomingMessage } from "node:http";
import type { AddressInfo } from "node:net";

// A local stand-in for the shares bucket (DigitalOcean Spaces in production): path-style PUT, GET and DELETE of
// objects kept in memory. It checks each request's AWS Signature Version 4 against the stub's own key, so a request
// the real bucket would refuse fails here too. Tests never reach a real bucket.

export const stubCredentials = { keyID: "stub-key-id", secret: "stub-secret", bucket: "openarc-shares-test", region: "fra1" };

export type S3Stub = {
  url: string;
  objects: Map<string, { body: Buffer; contentType: string }>;
  faults: { failAfterPut?: number; failDelete?: string; redirectGet?: string };
  environment: Record<string, string>;
  stop: () => Promise<void>;
};

const hmac = (key: Buffer | string, data: string) => createHmac("sha256", key).update(data).digest();
const sha256 = (data: Buffer | string) => createHash("sha256").update(data).digest("hex");

/** Whether the request carries the signature the stub's key gives it. */
function signatureIsValid(request: IncomingMessage, path: string, body: Buffer): boolean {
  const authorization = request.headers.authorization ?? "";
  const match = /^AWS4-HMAC-SHA256 Credential=([^/]+)\/(\d{8})\/([^/]+)\/s3\/aws4_request, SignedHeaders=([^,]+), Signature=([0-9a-f]{64})$/.exec(authorization);
  if (!match) return false;
  const [, keyID, date, region, signedHeaders, signature] = match;
  if (keyID !== stubCredentials.keyID || region !== stubCredentials.region) return false;
  const payloadHash = request.headers["x-amz-content-sha256"];
  if (payloadHash !== sha256(body)) return false;
  const amzDate = String(request.headers["x-amz-date"] ?? "");
  const names = signedHeaders.split(";");
  if (!names.includes("host") || !names.includes("x-amz-date")) return false;
  if (request.method === "PUT" && (!names.includes("x-amz-acl") || request.headers["x-amz-acl"] !== "private")) return false;
  const canonicalHeaders = names.map((name) => `${name}:${String(request.headers[name] ?? "").trim()}\n`).join("");
  const canonicalPath = path.replace(/[^A-Za-z0-9\-._~/]/g, (character) =>
    [...Buffer.from(character)].map((byte) => `%${byte.toString(16).toUpperCase().padStart(2, "0")}`).join(""));
  const canonical = `${request.method}\n${canonicalPath}\n\n${canonicalHeaders}\n${signedHeaders}\n${payloadHash}`;
  const scope = `${date}/${region}/s3/aws4_request`;
  const toSign = `AWS4-HMAC-SHA256\n${amzDate}\n${scope}\n${sha256(canonical)}`;
  let key = hmac(`AWS4${stubCredentials.secret}`, date);
  for (const part of [region, "s3", "aws4_request"]) key = hmac(key, part);
  return createHmac("sha256", key).update(toSign).digest("hex") === signature;
}

export async function startS3Stub(): Promise<S3Stub> {
  const objects = new Map<string, { body: Buffer; contentType: string }>();
  const faults: S3Stub["faults"] = {};
  const server = createServer(async (request, response) => {
    const chunks: Buffer[] = [];
    for await (const chunk of request) chunks.push(chunk as Buffer);
    const body = Buffer.concat(chunks);
    const path = decodeURIComponent(new URL(request.url ?? "/", "http://stub").pathname);
    if (path === "/redirect-target") {
      response.writeHead(200, { "content-length": 12 }).end("wrong origin");
      return;
    }
    const prefix = `/${stubCredentials.bucket}/`;
    if (!path.startsWith(prefix) || !signatureIsValid(request, new URL(request.url ?? "/", "http://stub").pathname, body)) {
      response.writeHead(403).end("SignatureDoesNotMatch");
      return;
    }
    const key = path.slice(prefix.length);
    switch (request.method) {
      case "PUT":
        objects.set(key, { body, contentType: String(request.headers["content-type"] ?? "application/octet-stream") });
        // The client cannot tell whether a failed PUT reached storage.
        if (faults.failAfterPut && --faults.failAfterPut === 0) {
          response.writeHead(503).end();
          return;
        }
        response.writeHead(200).end();
        return;
      case "GET": {
        if (faults.redirectGet) {
          response.writeHead(307, { location: faults.redirectGet }).end();
          return;
        }
        const object = objects.get(key);
        if (!object) {
          response.writeHead(404).end("NoSuchKey");
          return;
        }
        response.writeHead(200, { "content-type": object.contentType, "content-length": object.body.length }).end(object.body);
        return;
      }
      case "DELETE":
        if (faults.failDelete === key) {
          response.writeHead(503).end();
          return;
        }
        objects.delete(key);
        response.writeHead(204).end();
        return;
      default:
        response.writeHead(405).end();
    }
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  return {
    url,
    objects,
    faults,
    environment: {
      OPENARC_SHARES_S3_ENDPOINT: url,
      OPENARC_SHARES_S3_BUCKET: stubCredentials.bucket,
      OPENARC_SHARES_S3_KEY_ID: stubCredentials.keyID,
      OPENARC_SHARES_S3_SECRET: stubCredentials.secret,
      OPENARC_SHARES_S3_REGION: stubCredentials.region
    },
    stop: () => new Promise<void>((resolve) => server.close(() => resolve()))
  };
}
