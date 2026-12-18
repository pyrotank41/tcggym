import { test } from "node:test";
import assert from "node:assert/strict";
import { issue, LIMITED, NOTICE } from "../supabase/functions/onepiece-cards/issue.mjs";

// No invitation or one_piece_access grant: open access needs only a session,
// the current agreement and good standing.
const player = { invited: false, accepted: true, blocked: false, online: true, one_piece: true, public_id: "private-player" };
const claimed = { one_piece: true, card_notice: true, limited: false, public_id: "private-player" };
function run({ status = player, claim = claimed, enabled = "yes", token = true, download = true, code = 200, calls = [] } = {}) {
  const config = {
    CARDS_ENABLED: enabled, CARDS_ACCOUNT: "0".repeat(32), CARDS_BUCKET: "private",
    CARDS_RELEASE: btoa(JSON.stringify({ prefix: "a".repeat(32), feed: "signed" })),
    SUPABASE_URL: "https://example.invalid",
  };
  const req = new Request("https://example.invalid", {
    method: "POST", headers: token ? { authorization: "Bearer example" } : {},
    body: JSON.stringify({ download, invited: true, path: "elsewhere" }),
  });
  return issue(req, key => config[key], async (url, init) => {
    calls.push(url);
    assert.equal(init.headers.authorization, "Bearer example");
    if (url === "https://example.invalid/rest/v1/rpc/account_status") return Response.json(status, { status: code });
    assert.equal(url, "https://example.invalid/rest/v1/rpc/claim_card_link");
    return Response.json(claim, { status: code });
  }, url => url.href);
}
test("an uninvited signed-in account that accepted the agreement gets a link", async () => {
  const calls = [];
  const r = await run({ calls });
  assert.equal(r.status, 200);
  assert.match((await r.json()).url, /onepiece\.tcgcards/);
  assert.deepEqual(calls, ["https://example.invalid/rest/v1/rpc/claim_card_link"]);
});
test("server refuses signed-out, expired, unaccepted, blocked and banned accounts", async () => {
  // The database reports blocked and banned accounts, and those without the
  // current agreement, as one_piece false. Signed out never reaches it.
  const refused = { one_piece: false };
  for (const options of [{ token: false }, { code: 401 }, { status: null, claim: null },
    { claim: refused, status: { ...player, accepted: false, online: false, one_piece: false } },
    { claim: refused, status: { ...player, blocked: true, online: false, one_piece: false } }]) {
    for (const download of [true, false]) {
      const r = await run({ ...options, download });
      assert.ok([401, 403].includes(r.status), JSON.stringify(options));
      assert.deepEqual(await r.json(), {});
    }
  }
  assert.equal((await run({ token: false })).status, 401);
});
test("the daily cap refuses further links with a plain message", async () => {
  const r = await run({ claim: { one_piece: true, card_notice: true, limited: true } });
  assert.equal(r.status, 429);
  assert.deepEqual(await r.json(), { error: LIMITED });
  assert.equal(LIMITED, "Too many downloads today. Try again tomorrow.");
  // A feed check issues no link, so it doesn't count and isn't capped.
  const calls = [];
  assert.equal((await run({ download: false, claim: { one_piece: true, limited: true }, calls })).status, 200);
  assert.deepEqual(calls, ["https://example.invalid/rest/v1/rpc/account_status"]);
});
test("kill switch closes issuance and feed checks even for existing accounts", async () => {
  for (const download of [true, false]) {
    const calls = [];
    const r = await run({ enabled: "no", download, calls });
    assert.equal(r.status, 503);
    assert.deepEqual(await r.json(), {});
    assert.deepEqual(calls, []);
  }
});
test("a malformed request or database reply never issues a link", async () => {
  for (const options of [{ download: "yes" }, { claim: { one_piece: true, card_notice: true } }, { claim: { one_piece: true, card_notice: true, limited: false } }]) {
    const r = await run(options);
    assert.ok([400, 503].includes(r.status), JSON.stringify(options));
    assert.equal((await r.json()).url, undefined);
  }
});
test("the feed check issues no URL and each download gets a fresh short grant", async () => {
  assert.deepEqual(await (await run({ download: false })).json(), { feed: "signed" });
  const a = await run();
  assert.match(a.headers.get("cache-control"), /no-store/);
  const url = new URL((await a.json()).url);
  assert.equal(url.pathname, "/private/" + "a".repeat(32) + "/onepiece.tcgcards");
  assert.equal(url.searchParams.get("X-Amz-Expires"), "120");
  assert.doesNotMatch(url.href, /private-player/);
  assert.notEqual((await (await run()).json()).url, url.href);
});
test("a download link needs the current card notice; a feed check doesn't", async () => {
  // Not accepted yet (or a newer notice version): a clear refusal the app turns into the notice.
  for (const claim of [{ one_piece: true, card_notice: false },
    // An older database without the notice never skips it.
    { one_piece: true, limited: false, public_id: "private-player" }]) {
    const r = await run({ claim });
    assert.equal(r.status, 403);
    assert.deepEqual(await r.json(), { error: NOTICE, card_notice: false });
  }
  assert.equal(NOTICE, "Accept the One Piece card notice to add the cards.");
  const r = await run({ claim: claimed });
  assert.equal(r.status, 200);
  assert.match((await r.json()).url, /onepiece\.tcgcards/);
  assert.deepEqual(await (await run({ download: false, status: { ...player, card_notice: false } })).json(), { feed: "signed" });
});
