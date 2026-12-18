import { AwsClient } from "npm:aws4fetch@1.0.20";
import { issue } from "./issue.mjs";

const get = (name: string) => Deno.env.get(name);
Deno.serve((request) => issue(request, get, fetch, async (url: URL) => {
  const client = new AwsClient({
    accessKeyId: get("CARDS_READ_ID")!, secretAccessKey: get("CARDS_READ_SECRET")!,
    service: "s3", region: "auto",
  });
  return (await client.sign(new Request(url), { aws: { signQuery: true } })).url;
}));
