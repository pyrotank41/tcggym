# Pebble Duel (example game)

A tiny original two-player game, built with JSON files only and **no engine changes**, to show how a new game is written
(see [`docs/QUICKSTART_NEW_GAME.md`](../../QUICKSTART_NEW_GAME.md)). Nothing here comes from any published game.

## Goal

Take your opponent's **life** from 5 to 0. You also lose if you must draw from an empty deck. After 40 turns the player
with more life wins.

## Set-up

Each player brings a 10-card deck (at most 3 copies of a card). Shuffle and draw 3 cards.

## A turn

1. **Ready:** stand up your pebbles.
2. **Draw** 1 card.
3. **Energy:** your maximum energy goes up by 1 (to at most 4) and you refill your energy to it.
4. **Main:** in any order, as often as you can:
   - **Play a card** by spending energy equal to its cost. A *pebble* goes to your field (at most 3); a *trick* goes to the discard pile.
   - **Attack** with a ready pebble (not on the turn it arrived): choose the other player; they lose life equal to the pebble's power
     and the pebble is tired until your next turn.

## Responses

When you are attacked you may play **Dodge** (cost 1, a trick) from your hand: the attack is cancelled.

## Cards

Five plain pebbles (power 1 to 5), **Spark Pebble** (when played, the opponent loses 1 life), **Scout Pebble** (when played, draw a card)
and **Dodge**. Two ready-made decks: `grey` and `sand`.

Play it: `cargo run -p tcggym-cli -- play --pack docs/examples/pebble-duel --seat 0` or run 200 random games with `--games 200`.
