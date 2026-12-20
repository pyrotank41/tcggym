// A small in-memory game that speaks the same wire format as the native backend. It exists for
// tests (and for running the interface in a plain browser). It is NOT the real engine and its
// rules are not Test game's: two players, a deck, hand, field and graveyard, mana, attacks and
// one response card. It keeps its real hidden data private and only ever hands out observations.

import type { EngineClient } from "./client.ts";
import type {
  CardInfo,
  Choice,
  GameSnapshot,
  HubRequest,
  HubUpdate,
  Handle,
  LogEntry,
  Observation,
  Outcome,
  OutcomeReason,
  PackInfo,
  PackSource,
  PrivatePackListing,
  PlayerView,
  ReplayFrame,
  ReplayInfo,
  ReplayListing,
  ReplaySource,
  SaveInfo,
  StartRequest,
  View,
} from "./types.ts";

const card = (id: string, name: string, kind: string, cost: number, power: number | null, text: string, extra: Partial<CardInfo> = {}): CardInfo => ({
  id,
  name,
  kind,
  stats: power === null ? { cost } : { cost, power },
  text,
  colors: [],
  traits: [],
  rarity: null,
  response_only: false,
  support: { status: "verified", missing: [], reopened: false },
  ...extra,
});

export const FAKE_PACK: PackInfo = {
  pack_id: "fake-pack",
  pack_version: "0.0.1",
  game: "fake",
  title: "Test game",
  ruleset_id: "fake-rules",
  ruleset_version: "0.0.1",
  rules_source: "Test double; not a real game",
  license: "AGPL-3.0-or-later",
  art: "own-faces",
  bundled: true,
  online_rooms: true,
  players: 2,
  stats: ["cost", "power"],
  zones: [
    { name: "deck", visibility: "hidden", capacity: null },
    { name: "hand", visibility: "owner", capacity: null },
    { name: "field", visibility: "public", capacity: 4 },
    { name: "graveyard", visibility: "public", capacity: null },
  ],
  counters: [
    { name: "life", initial: 12, max: null },
    { name: "max_mana", initial: 0, max: 6 },
    { name: "mana", initial: 0, max: null },
  ],
  roles: { library: "deck", hand: "hand", trash: "graveyard", board: "field" },
  kinds: [
    { name: "creature", play_to: "field" },
    { name: "spell", play_to: "graveyard" },
  ],
  phases: ["refresh", "draw", "mana", "main", "end"],
  deck_min: 12,
  deck_max: 12,
  max_copies: 4,
  turn_limit: 12,
  decks: [
    { id: "ash", name: "Ash", size: 12, cards: [["F-001", 4], ["F-002", 3], ["F-003", 2], ["F-005", 3]] },
    { id: "moss", name: "Moss", size: 12, cards: [["F-001", 2], ["F-002", 3], ["F-003", 3], ["F-004", 4]] },
  ],
  cards: [
    card("F-001", "Ember Pup", "creature", 1, 2, "A small, loud creature."),
    card("F-002", "Stone Warden", "creature", 2, 3, "Heavy and slow."),
    card("F-003", "Glow Moth", "creature", 1, 1, "Drifts toward light."),
    card("F-004", "Mirror Veil", "spell", 2, null, "Response to an attack on you: cancel it.", { response_only: true }),
    card("F-005", "Zap", "spell", 1, null, "The opponent loses 2 life."),
    card("F-006", "Far Seer", "creature", 3, 2, "Search your deck.", { support: { status: "needs-block", missing: ["search"], reopened: false } }),
  ],
};

interface Cd {
  handle: Handle;
  id: string;
  rested: boolean;
}
interface Pl {
  life: number;
  maxMana: number;
  mana: number;
  deck: Cd[];
  hand: Cd[];
  field: Cd[];
  grave: Cd[];
}
interface Prompt {
  player: number;
  attacker: Handle;
  target: { kind: "player"; seat: number };
}
interface FState {
  turn: number;
  active: number;
  players: Pl[];
  prompt: Prompt | null;
  history: Choice[];
  result: { winner: number | null; kind: OutcomeReason["kind"] } | null;
}

function lcg(seed: number) {
  let s = seed >>> 0 || 1;
  return () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s / 4294967296;
  };
}

const TURN_LIMIT = 12;

function deal(seed: number, decks: string[]): FState {
  const rnd = lcg(seed);
  const handles = Array.from({ length: 24 }, (_, i) => i + 1);
  for (let i = handles.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [handles[i], handles[j]] = [handles[j]!, handles[i]!];
  }
  let h = 0;
  const players: Pl[] = decks.map((d) => {
    const ids = FAKE_PACK.decks.find((x) => x.id === d)!.cards.flatMap(([id, n]) => Array<string>(n).fill(id));
    for (let i = ids.length - 1; i > 0; i--) {
      const j = Math.floor(rnd() * (i + 1));
      [ids[i], ids[j]] = [ids[j]!, ids[i]!];
    }
    const deck: Cd[] = ids.map((id) => ({ handle: handles[h++]!, id, rested: false }));
    return { life: 12, maxMana: 0, mana: 0, deck, hand: [], field: [], grave: [] };
  });
  players.forEach((p, i) => p.hand.push(...p.deck.splice(0, i === 0 ? 4 : 5)));
  const st: FState = { turn: 1, active: 0, players, prompt: null, history: [], result: null };
  startTurn(st);
  return st;
}

function startTurn(st: FState) {
  const p = st.players[st.active]!;
  p.field.forEach((c) => (c.rested = false));
  const top = p.deck.shift();
  if (top) p.hand.push(top);
  p.maxMana = Math.min(6, p.maxMana + 1);
  p.mana = p.maxMana;
}

const info = (id: string) => FAKE_PACK.cards.find((c) => c.id === id)!;
const cost = (c: Cd) => info(c.id).stats.cost ?? 0;
const power = (c: Cd) => info(c.id).stats.power ?? 0;

function decisionMaker(st: FState): number | null {
  return st.result ? null : st.prompt ? st.prompt.player : st.active;
}

function legal(st: FState): Choice[] {
  if (st.result) return [];
  const out: Choice[] = [];
  if (st.prompt) {
    const p = st.players[st.prompt.player]!;
    out.push({ type: "pass" });
    for (const c of p.hand) if (info(c.id).response_only && cost(c) <= p.mana) out.push({ type: "select", card: c.handle });
    return out;
  }
  const me = st.players[st.active]!;
  const opp = st.players[1 - st.active]!;
  for (const c of me.hand) {
    const def = info(c.id);
    if (def.response_only || def.support.status === "needs-block" || cost(c) > me.mana) continue;
    if (def.kind === "creature" && me.field.length >= 4) continue;
    out.push({ type: "play", action: 0, card: c.handle });
  }
  for (const c of me.field) {
    if (c.rested) continue;
    out.push({ type: "attack", action: 1, attacker: c.handle, target: { kind: "player", seat: 1 - st.active } });
    for (const t of opp.field) out.push({ type: "attack", action: 1, attacker: c.handle, target: { kind: "unit", card: t.handle } });
  }
  out.push({ type: "end-phase" });
  return out;
}

function checkEnd(st: FState) {
  for (let i = 0; i < 2; i++) if (st.players[i]!.life <= 0) st.result = { winner: 1 - i, kind: "counter-loss" };
  if (!st.result && st.turn > TURN_LIMIT) {
    const [a, b] = [st.players[0]!.life, st.players[1]!.life];
    st.result = { winner: a === b ? null : a > b ? 0 : 1, kind: "turn-limit" };
  }
}

function resolveAttack(st: FState, attackerSeat: number, attacker: Cd, target: { kind: "player"; seat: number } | { kind: "unit"; card: Handle }) {
  const me = st.players[attackerSeat]!;
  const opp = st.players[1 - attackerSeat]!;
  if (target.kind === "player") {
    opp.life -= power(attacker);
  } else {
    const t = opp.field.find((c) => c.handle === target.card)!;
    const [pa, pt] = [power(attacker), power(t)];
    if (pa >= pt) opp.field.splice(opp.field.indexOf(t), 1), opp.grave.push(t);
    if (pt >= pa) me.field.splice(me.field.indexOf(attacker), 1), me.grave.push(attacker);
  }
}

function apply(st: FState, choice: Choice) {
  const key = JSON.stringify(choice);
  if (!legal(st).some((c) => JSON.stringify(c) === key)) throw new Error("that choice is not in the legal choice list");
  st.history.push(choice);
  if (st.prompt) {
    const pr = st.prompt;
    const defender = st.players[pr.player]!;
    const attackerSeat = 1 - pr.player;
    const attacker = st.players[attackerSeat]!.field.find((c) => c.handle === pr.attacker)!;
    st.prompt = null;
    if (choice.type === "select") {
      const veil = defender.hand.find((c) => c.handle === choice.card)!;
      defender.hand.splice(defender.hand.indexOf(veil), 1);
      defender.grave.push(veil);
      defender.mana -= cost(veil);
    } else {
      resolveAttack(st, attackerSeat, attacker, pr.target);
    }
    checkEnd(st);
    return;
  }
  const me = st.players[st.active]!;
  const opp = st.players[1 - st.active]!;
  switch (choice.type) {
    case "end-phase":
      st.active = 1 - st.active;
      if (st.active === 0) st.turn++;
      if (st.turn > TURN_LIMIT) return checkEnd(st);
      startTurn(st);
      break;
    case "play": {
      const c = me.hand.find((x) => x.handle === choice.card)!;
      me.hand.splice(me.hand.indexOf(c), 1);
      me.mana -= cost(c);
      if (info(c.id).kind === "creature") {
        c.rested = true;
        me.field.push(c);
      } else {
        opp.life -= 2;
        me.grave.push(c);
      }
      break;
    }
    case "attack": {
      const a = me.field.find((c) => c.handle === choice.attacker)!;
      a.rested = true;
      if (choice.target.kind === "player") st.prompt = { player: 1 - st.active, attacker: a.handle, target: choice.target };
      else resolveAttack(st, st.active, a, choice.target);
      break;
    }
    default:
      throw new Error("unexpected choice");
  }
  checkEnd(st);
}

function observe(st: FState, seat: number, gameDecks: string[]): Observation {
  const players: PlayerView[] = st.players.map((p, s) => {
    const vis = (cs: Cd[]) => cs.map((c) => ({ handle: c.handle, id: c.id, rested: c.rested, mods: [] }));
    return {
      seat: s,
      alive: p.life > 0,
      counters: [
        { name: "life", value: p.life },
        { name: "max_mana", value: p.maxMana },
        { name: "mana", value: p.mana },
      ],
      zones: [
        { name: "deck", count: p.deck.length, cards: null },
        { name: "hand", count: p.hand.length, cards: s === seat ? vis(p.hand) : null },
        { name: "field", count: p.field.length, cards: vis(p.field) },
        { name: "graveyard", count: p.grave.length, cards: vis(p.grave) },
      ],
    };
  });
  const dm = decisionMaker(st);
  const mine = dm === seat;
  const prompt =
    st.prompt && st.prompt.player === seat
      ? {
          purpose: "respond",
          options: [
            { kind: "pass" as const },
            ...legal(st)
              .filter((c) => c.type === "select")
              .map((c) => {
                const h = (c as { card: Handle }).card;
                const cd = st.players[seat]!.hand.find((x) => x.handle === h)!;
                return { kind: "card" as const, card: h, seat, zone: "hand", id: cd.id };
              }),
          ],
        }
      : null;
  const view: View = {
    viewer: seat,
    turn: st.turn,
    active: st.active,
    phase: "main",
    decision_maker: dm,
    result: st.result ? { winner: st.result.winner, reason: st.result.kind === "counter-loss" ? { kind: "counter-loss", counter: "life" } : { kind: "turn-limit" } } : null,
    players,
    prompt,
    legal_choices: mine ? legal(st) : [],
  };
  return {
    format: 1,
    ruleset_id: FAKE_PACK.ruleset_id,
    ruleset_version: FAKE_PACK.ruleset_version,
    pack_id: FAKE_PACK.pack_id,
    pack_version: FAKE_PACK.pack_version,
    pack_hash: "fake",
    decks: gameDecks,
    phase_started: true,
    actions_this_turn: 0,
    pending: st.prompt ? [{ kind: "battle", player: 1 - st.prompt.player, source: st.prompt.attacker, target: st.prompt.target, action: 1 }] : [],
    exposed: [[], []],
    view,
  };
}

function describe(st: FState, seat: number, who: number, c: Choice): string {
  const a = who === seat ? "You" : "Opponent";
  const nameOf = (h: Handle) => {
    for (const p of st.players) for (const z of [p.field, p.grave, ...(p === st.players[seat] ? [p.hand] : [])]) {
      const f = z.find((x) => x.handle === h);
      if (f) return info(f.id).name;
    }
    return "a card";
  };
  switch (c.type) {
    case "play":
      return `${a} ${who === seat ? "play" : "plays"} ${nameOf(c.card)}.`;
    case "attack":
      return `${a} ${who === seat ? "attack" : "attacks"} with ${nameOf(c.attacker)}.`;
    case "end-phase":
      return `${a} ${who === seat ? "end" : "ends"} the main phase.`;
    case "pass":
      return `${a} ${who === seat ? "pass" : "passes"}.`;
    default:
      return `${a} chose.`;
  }
}

interface Game {
  id: number;
  seed: number;
  decks: string[];
  human: number;
  st: FState;
  conceded: boolean;
}

/** In-memory backend with the native backend's contract. */
export class FakeClient implements EngineClient {
  readonly bundledSources: PackSource[] = [{ kind: "onepiece" }];
  private games = new Map<number, Game>();
  private hubs = new Map<number, HubRequest>();
  private handovers = new Set<number>();
  private saves = new Map<string, { seed: number; decks: string[]; human: number; history: Choice[]; request?: HubRequest }>();
  private replays = new Map<string, { seed: number; decks: string[]; history: Choice[] }>();
  private open = new Map<number, { seed: number; decks: string[]; history: Choice[] }>();
  private nextId = 1;
  /** Test hook: the seed every new game uses unless the request names one. */
  defaultSeed = 4242;
  /** Every game snapshot and replay frame handed out, as JSON text (so tests can search it). */
  readonly handedOut: string[] = [];
  packLoaded = false;

  private out<T>(v: T): T {
    this.handedOut.push(JSON.stringify(v));
    return v;
  }

  async loadPack(source: PackSource): Promise<PackInfo> {
    if (source.kind === "folder" || source.kind === "private") throw new Error("the fake backend only has the bundled pack");
    if (source.kind === "gin-rummy") throw new Error("Gin Rummy needs the real engine. The browser preview only has a small test game.");
    this.packLoaded = true;
    return FAKE_PACK;
  }
  async listPrivatePacks(): Promise<PrivatePackListing[]> {
    return [];
  }
  async packInfo(packId: string) {
    if (packId !== FAKE_PACK.pack_id) throw new Error(`pack \`${packId}\` is not loaded`);
    return FAKE_PACK;
  }
  /** Test hook: what the opponent really holds (never given to the interface). */
  secrets(gameId: number) {
    const g = this.game(gameId);
    const opp = g.st.players[1 - g.human]!;
    return { hand: opp.hand.map((c) => c.id), deck: opp.deck.map((c) => c.id), handles: [...opp.hand, ...opp.deck].map((c) => c.handle), seed: String(g.seed) };
  }
  private game(id: number) {
    const g = this.games.get(id);
    if (!g) throw new Error(`no game ${id}`);
    return g;
  }
  private status(g: Game) {
    return g.conceded || g.st.result ? "over" : decisionMaker(g.st) === g.human ? "your-move" : "waiting-for-opponent";
  }
  private snap(g: Game, log: LogEntry[] = []): GameSnapshot {
    const over = g.conceded || g.st.result;
    let outcome: Outcome | null = null;
    if (over) {
      const r = g.st.result;
      outcome = g.conceded
        ? { winner: 1 - g.human, reason: { kind: "conceded" }, turn: g.st.turn, seed: String(g.seed), decks: g.decks }
        : { winner: r!.winner, reason: r!.kind === "counter-loss" ? { kind: "counter-loss", counter: "life" } : { kind: "turn-limit" }, turn: g.st.turn, seed: String(g.seed), decks: g.decks };
    }
    const hub = this.hubs.get(g.id)?.hub;
    return this.out({ ...(hub ? { hub: { mode: hub.mode, match_id: hub.match_id, level: hub.level, format: hub.format, ...(hub.player_names?.length ? { player_names: hub.player_names } : {}), rules_version: FAKE_PACK.pack_version } } : {}), game_id: g.id, pack_id: FAKE_PACK.pack_id, human_seat: g.human, status: this.status(g), observation: observe(g.st, g.human, g.decks), log, outcome });
  }
  private start(r: StartRequest) {
    if (r.decks.length !== 2) throw new Error("this game has 2 players");
    const seed = r.seed ? Number(r.seed) : this.defaultSeed;
    if (!Number.isFinite(seed)) throw new Error(`seed \`${r.seed}\` is not a whole number`);
    const g: Game = { id: this.nextId++, seed, decks: r.decks, human: r.human_seat, st: deal(seed, r.decks), conceded: false };
    this.games.set(g.id, g);
    return g;
  }
  async startGame(request: StartRequest) {
    return this.snap(this.start(request));
  }
  private hide(g: Game): HubUpdate {
    this.handovers.add(g.id);
    const hub = this.hubs.get(g.id)?.hub;
    return this.out({ game_id: g.id, pack_id: FAKE_PACK.pack_id, handover: g.human,
      ...(hub ? { hub: { match_id: hub.match_id, mode: hub.mode, ...(hub.player_names?.length ? { player_names: hub.player_names } : {}) } } : {}) });
  }
  /** Seats on this computer: pass and play hides the board between seats, solo follows the deciding seat. */
  private local(id: number) {
    const mode = this.hubs.get(id)?.hub.mode;
    return mode === "friend" || mode === "solo" ? mode : null;
  }
  private follow(g: Game, log: LogEntry[] = []): HubUpdate {
    const next = decisionMaker(g.st);
    const local = this.local(g.id);
    if (local && !g.conceded && !g.st.result && next !== null && next !== g.human) {
      g.human = next;
      if (local === "friend") return this.hide(g);
    }
    return this.snap(g, log);
  }
  async startHub(request: HubRequest): Promise<HubUpdate> {
    const names = request.hub.player_names ?? [];
    if (names.length > request.decks.length || names.some((n) => n.trim().length > 24 || /\p{Cc}/u.test(n))) throw new Error("Choose a shorter player name.");
    const g = this.start(request);
    this.hubs.set(g.id, request);
    if (this.local(g.id)) {
      g.human = decisionMaker(g.st)!;
      if (request.hub.mode === "friend") return this.hide(g);
    }
    return this.snap(g);
  }
  async revealSeat(id: number) {
    if (!this.handovers.delete(id)) throw new Error("No handover is pending.");
    return this.snap(this.game(id));
  }
  async chooseHub(id: number, choice: Choice): Promise<HubUpdate> {
    const g = this.game(id);
    if (this.handovers.has(id) || this.status(g) !== "your-move") throw new Error("It is not your move.");
    return this.follow(g, this.step(g, choice));
  }
  async rematchHub(id: number, matchId: string) {
    const previous = this.hubs.get(id);
    if (!previous) throw new Error("No match to replay.");
    return this.startHub({ ...previous, seed: null, hub: { ...previous.hub, match_id: matchId } });
  }
  async snapshot(id: number) {
    if (this.handovers.has(id)) throw new Error("A handover is pending.");
    return this.snap(this.game(id));
  }
  private step(g: Game, c: Choice) {
    const who = decisionMaker(g.st)!;
    apply(g.st, c);
    return [{ seat: who, text: describe(g.st, g.human, who, c) }];
  }
  async choose(id: number, c: Choice) {
    const g = this.game(id);
    if (this.status(g) === "over") throw new Error("the game is over");
    if (decisionMaker(g.st) !== g.human) throw new Error("it is not your move");
    return this.snap(g, this.step(g, c));
  }
  async programMove(id: number) {
    const g = this.game(id);
    if (this.local(id)) throw new Error("It is not a program move.");
    if (this.status(g) === "over") throw new Error("the game is over");
    if (decisionMaker(g.st) === g.human) throw new Error("it is your move, not the program's");
    const ls = legal(g.st);
    const rnd = lcg(g.seed ^ (g.st.history.length * 7919));
    return this.snap(g, this.step(g, ls[Math.floor(rnd() * ls.length)]!));
  }
  async concede(id: number) {
    const g = this.game(id);
    if (this.status(g) === "over") throw new Error("the game is already over");
    g.conceded = true;
    return this.snap(g, [{ seat: g.human, text: "You concede." }]);
  }
  async closeGame(id: number) {
    this.games.delete(id);
    this.hubs.delete(id);
    this.handovers.delete(id);
  }
  async saveGame(id: number): Promise<SaveInfo> {
    const g = this.game(id);
    if (this.status(g) === "over") throw new Error("a finished game cannot be saved; export its replay instead");
    const sid = `save-${this.saves.size + 1}`;
    const request = this.hubs.get(id);
    this.saves.set(sid, { seed: g.seed, decks: g.decks, human: g.human, history: [...g.st.history], request });
    return { id: sid, pack_id: FAKE_PACK.pack_id, decks: g.decks, human_seat: g.human, turn: g.st.turn, modified: null, ...(request ? this.listing(request) : {}) };
  }
  /** What a save of the app's own modes tells the Continue strip. Leaders are face up from the start. */
  private listing(request: HubRequest): Pick<SaveInfo, "mode" | "level" | "format" | "leaders"> {
    return { mode: request.hub.mode, level: request.hub.level, format: request.hub.format ?? null, leaders: request.decks.map((d) => `${d} leader`) };
  }
  async listSaves(): Promise<SaveInfo[]> {
    return [...this.saves].map(([id, s]) => ({ id, pack_id: FAKE_PACK.pack_id, decks: s.decks, human_seat: s.human, turn: 1, modified: null, ...(s.request ? this.listing(s.request) : {}) }));
  }
  async deleteSave(id: string) {
    if (!this.saves.delete(id)) throw new Error(`no save ${id}`);
  }
  async loadGame(sid: string) {
    const s = this.saves.get(sid);
    if (!s) throw new Error(`no save ${sid}`);
    const st = deal(s.seed, s.decks);
    for (const c of s.history) apply(st, c);
    const g: Game = { id: this.nextId++, seed: s.seed, decks: s.decks, human: s.human, st, conceded: false };
    this.games.set(g.id, g);
    if (s.request) this.hubs.set(g.id, s.request);
    return this.snap(g);
  }
  /** Resume a saved game of the app's own modes: pass and play hands over first, solo shows the deciding seat. */
  async loadHub(sid: string): Promise<HubUpdate> {
    const first = await this.loadGame(sid);
    const g = this.game(first.game_id);
    if (this.local(g.id) === "friend") {
      g.human = decisionMaker(g.st) ?? g.human;
      return this.hide(g);
    }
    return this.follow(g);
  }
  async exportReplay(id: number, dest?: string | null) {
    const g = this.game(id);
    if (this.status(g) !== "over") throw new Error("a replay holds the seed, so it can only be exported once the game is over");
    const rid = dest ?? `replay-${this.replays.size + 1}`;
    this.replays.set(rid, { seed: g.seed, decks: g.decks, history: [...g.st.history] });
    return rid;
  }
  async listReplays(): Promise<ReplayListing[]> {
    return [...this.replays].map(([id, r]) => ({ id, pack_id: FAKE_PACK.pack_id, decks: r.decks, steps: r.history.length, modified: null }));
  }
  async openReplay(source: ReplaySource): Promise<ReplayInfo> {
    const key = source.kind === "saved" ? source.id : source.path;
    const r = this.replays.get(key);
    if (!r) throw new Error(`no replay ${key}`);
    const rid = this.nextId++;
    this.open.set(rid, r);
    return { replay_id: rid, pack_id: FAKE_PACK.pack_id, decks: r.decks, total_steps: r.history.length, players: 2, outcome: null };
  }
  async replayFrame(rid: number, step: number, seat: number): Promise<ReplayFrame> {
    const r = this.open.get(rid);
    if (!r) throw new Error(`no replay ${rid}`);
    if (step > r.history.length) throw new Error("past the end");
    const st = deal(r.seed, r.decks);
    const log: LogEntry[] = [];
    for (const c of r.history.slice(0, step)) {
      const who = decisionMaker(st)!;
      apply(st, c);
      log.push({ seat: who, text: describe(st, seat, who, c) });
    }
    return this.out({ replay_id: rid, step, total_steps: r.history.length, observation: observe(st, seat, r.decks), log });
  }
  async closeReplay(rid: number) {
    this.open.delete(rid);
  }
  async cardArt(): Promise<string | null> {
    return null;
  }
}
