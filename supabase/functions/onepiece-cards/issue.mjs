// Only the player's own authenticated PostgREST session can establish eligibility.
// The caller cannot choose a storage path, account, version or signing lifetime.
// Eligibility is the online-play rule: signed in, current agreement accepted,
// not blocked or banned. A download link also needs the current One Piece
// card notice accepted. The database also caps links per account per day.
export const LIMITED = "Too many downloads today. Try again tomorrow.";
export const NOTICE = "Accept the One Piece card notice to add the cards.";
export async function issue(request, get, fetcher, sign) {
  const reply = (status, data = {}) => Response.json(data, {
    status, headers: { "Cache-Control": "private, no-store" },
  });
  if (request.method !== "POST") return reply(405);
  if (get("CARDS_ENABLED") !== "yes") return reply(503);
  const session = request.headers.get("authorization");
  if (!/^Bearer [^\s]+$/i.test(session ?? "")) return reply(401);
  try {
    const { prefix, feed } = JSON.parse(atob(get("CARDS_RELEASE")));
    const account = get("CARDS_ACCOUNT");
    const bucket = get("CARDS_BUCKET");
    if (!/^[a-f0-9]{32}$/.test(prefix) || !/^[a-f0-9]{32}$/.test(account) ||
        !/^[a-z0-9-]{3,63}$/.test(bucket ?? "") || typeof feed !== "string") return reply(503);
    const body = await request.json().catch(() => null);
    if (body?.download !== true && body?.download !== false) return reply(400);
    // A feed check only reads the status. A download counts toward the daily cap.
    const result = await fetcher(get("SUPABASE_URL") + "/rest/v1/rpc/" +
      (body.download ? "claim_card_link" : "account_status"), {
      method: "POST", redirect: "error", body: "{}",
      headers: { authorization: session, apikey: get("SUPABASE_ANON_KEY"), "content-type": "application/json" },
    });
    if (!result.ok) return reply(result.status === 401 ? 401 : 403);
    const status = await result.json();
    if (status?.one_piece !== true) return reply(403);
    if (!body.download) return status.accepted === true ? reply(200, { feed }) : reply(403);
    // An older database omits card_notice: refuse rather than skip the notice.
    if (status.card_notice !== true) return reply(403, { error: NOTICE, card_notice: false });
    if (status.limited === true) return reply(429, { error: LIMITED });
    if (status.limited !== false || typeof status.public_id !== "string" || !status.public_id) return reply(503);
    const url = new URL(`https://${account}.r2.cloudflarestorage.com/${bucket}/${prefix}/onepiece.tcgcards`);
    url.searchParams.set("X-Amz-Expires", "120");
    // A fresh opaque account-specific grant, with no persistent player identifier in the URL.
    const grant = await crypto.subtle.digest("SHA-256",
      new TextEncoder().encode(status.public_id + ":" + crypto.randomUUID()));
    url.searchParams.set("grant", Array.from(new Uint8Array(grant), n => n.toString(16).padStart(2, "0")).join(""));
    return reply(200, { feed, url: await sign(url) });
  } catch {
    return reply(503);
  }
}
